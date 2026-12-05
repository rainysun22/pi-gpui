mod app;
mod file_index;
mod model;
mod pi_files;
mod rpc;
mod session_index;

use gpui_kit::*;

const USAGE: &str = "\
pi-gpui — a native desktop client for the pi coding agent

Usage: pi-gpui [options]

Options:
  --pi <path>        pi executable to launch (default: `pi` on PATH,
                     or $PI_GPUI_PI_BIN)
  -c, --continue     Continue the most recent session in this directory
  --session <id|path>
                     Open a session by id or file path
  -r, --resume       Not supported: pi --resume opens its interactive
                     session picker, which RPC mode cannot drive. Use
                     --session <id|path> instead.
  --approve-project  Pass --approve to pi, skipping its project-resource
                     trust prompt. Off by default; this is not the same as
                     approving individual tool calls.
  -h, --help         Show this help
";

struct Args {
    program: Option<String>,
    approve_project: bool,
    continue_latest: bool,
    resume: bool,
    session: Option<String>,
    help: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        program: None,
        approve_project: false,
        continue_latest: false,
        resume: false,
        session: None,
        help: false,
    };
    let mut raw = std::env::args().skip(1);
    let mut only_positional = false;
    while let Some(arg) = raw.next() {
        if only_positional {
            return Err(format!("unexpected argument: {arg}"));
        }
        match arg.as_str() {
            "--" => only_positional = true,
            "--pi" => {
                args.program = Some(raw.next().ok_or_else(|| "--pi needs a path".to_string())?);
            }
            "-c" | "--continue" => args.continue_latest = true,
            "-r" | "--resume" => args.resume = true,
            "--session" => {
                let value = raw
                    .next()
                    .ok_or_else(|| "--session needs a session id or path".to_string())?;
                args.session = Some(value);
            }
            "-h" | "--help" => args.help = true,
            "--approve-project" => args.approve_project = true,
            other => {
                if let Some(path) = other.strip_prefix("--pi=") {
                    if path.is_empty() {
                        return Err("--pi needs a path".to_string());
                    }
                    args.program = Some(path.to_string());
                } else if let Some(value) = other.strip_prefix("--session=") {
                    args.session = Some(value.to_string());
                } else {
                    return Err(format!("unknown option: {other}"));
                }
            }
        }
    }
    Ok(args)
}

fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("pi-gpui: {error}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    if args.help {
        println!("{USAGE}");
        return;
    }
    if let Err(error) =
        rpc::validate_session_flags(args.continue_latest, args.resume, args.session.as_deref())
    {
        eprintln!("pi-gpui: {error}\n\n{USAGE}");
        std::process::exit(2);
    }
    rpc::configure(rpc::LaunchConfig {
        program: args.program,
        approve_project: args.approve_project,
        continue_latest: args.continue_latest,
        session: args.session,
    });

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(120.), px(80.)),
                    size(px(1320.), px(860.)),
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("pi".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| app::PiApp::new(window, cx))
            })
            .expect("failed to open window");
        });
}
