//! JSON-RPC transport for `pi --mode rpc`.
//!
//! The child process speaks newline-delimited JSON. We own both directions:
//! a reader thread turns stdout lines into events for the UI task, and
//! requests are written straight to the child's stdin.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{App, Global};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub enum ClientEvent {
    Line(String),
    Stderr(String),
    Exited(Option<i32>),
}

#[derive(Clone)]
pub struct PiClient {
    stdin: Arc<Mutex<Option<std::process::ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    next_id: Arc<Mutex<u64>>,
    #[allow(dead_code)]
    pub cwd: String,
}

pub struct ClientGlobal(pub PiClient);

impl Global for ClientGlobal {}

impl PiClient {
    /// A client that is not attached to a process; requests are dropped.
    pub fn offline(cwd: String) -> Self {
        Self {
            stdin: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
            next_id: Arc::new(Mutex::new(0)),
            cwd,
        }
    }

    pub fn spawn(cwd: String) -> std::io::Result<(Self, UnboundedReceiver<ClientEvent>)> {
        let (tx, rx) = unbounded();

        let mut command = Command::new("cmd");
        command
            .args(["/C", "pi", "--mode", "rpc", "--approve"])
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("NO_COLOR", "1")
            .env("FORCE_COLOR", "0");

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let mut child = command.spawn()?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        if let Some(stdout) = stdout {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines() {
                    match line {
                        Ok(line) => {
                            if line.trim().is_empty() {
                                continue;
                            }
                            if tx.unbounded_send(ClientEvent::Line(line)).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        if let Some(stderr) = stderr {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines() {
                    match line {
                        Ok(line) => {
                            if line.trim().is_empty() {
                                continue;
                            }
                            if tx.unbounded_send(ClientEvent::Stderr(line)).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        let child_slot = Arc::new(Mutex::new(Some(child)));
        {
            let tx = tx.clone();
            let child_slot = child_slot.clone();
            std::thread::spawn(move || {
                loop {
                    let mut slot = child_slot.lock().unwrap();
                    let Some(child) = slot.as_mut() else { break };
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let _ = tx.unbounded_send(ClientEvent::Exited(status.code()));
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => {
                            let _ = tx.unbounded_send(ClientEvent::Exited(None));
                            break;
                        }
                    }
                    drop(slot);
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            });
        }

        Ok((
            Self {
                stdin: Arc::new(Mutex::new(stdin)),
                child: child_slot,
                next_id: Arc::new(Mutex::new(0)),
                cwd,
            },
            rx,
        ))
    }

    /// Send one command; the id is generated and returned so responses can be
    /// matched to the request that caused them.
    pub fn request(&self, kind: &str, mut params: Value) -> String {
        let id = {
            let mut n = self.next_id.lock().unwrap();
            *n += 1;
            format!("rpc-{}", *n)
        };
        if let Value::Object(map) = &mut params {
            map.insert("type".to_string(), json!(kind));
            map.insert("id".to_string(), json!(id));
        }
        self.write_line(&params.to_string());
        id
    }

    /// Write a protocol record verbatim (no generated id).
    pub fn send(&self, value: Value) {
        self.write_line(&value.to_string());
    }

    fn write_line(&self, line: &str) {
        let mut ok = false;
        if let Ok(mut guard) = self.stdin.lock()
            && let Some(stdin) = guard.as_mut()
        {
            ok = stdin.write_all(line.as_bytes()).is_ok()
                && stdin
                    .write_all(
                        b"
",
                    )
                    .is_ok()
                && stdin.flush().is_ok();
        }
        if !ok {
            eprintln!("pi-gpui: failed to write protocol line to pi");
        }
    }

    #[allow(dead_code)]
    pub fn is_alive(&self) -> bool {
        self.stdin.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.stdin.lock() {
            guard.take();
        }
        if let Ok(mut guard) = self.child.lock() {
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
            guard.take();
        }
    }
}

pub fn client(cx: &App) -> PiClient {
    cx.global::<ClientGlobal>().0.clone()
}

pub fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
