mod app;
mod model;
mod rpc;

use gpui_kit::*;

const USAGE: &str = "\
pi-gpui — a native desktop client for the pi coding agent

Usage: pi-gpui [options]

Options:
  --pi <path>        pi executable to launch (default: `pi` on PATH,
                     or $PI_GPUI_PI_BIN)
  --approve-project  Pass --approve to pi, skipping its project-resource
                     trust prompt. Off by default; this is not the same as
                     approving individual tool calls.
  -h, --help         Show this help
";

struct Args {
    program: Option<String>,
    approve_project: bool,
    help: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        program: None,
        approve_project: false,
        help: false,
    };
    let mut raw = std::env::args().skip(1);
    while let Some(arg) = raw.next() {
        match arg.as_str() {
            "--pi" => {
                args.program = Some(raw.next().ok_or_else(|| "--pi needs a path".to_string())?);
            }
            "-h" | "--help" => args.help = true,
            "--approve-project" => args.approve_project = true,
            other => match other.strip_prefix("--pi=") {
                Some(path) if !path.is_empty() => args.program = Some(path.to_string()),
                _ => return Err(format!("unknown option: {other}")),
            },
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
    rpc::configure(rpc::LaunchConfig {
        program: args.program,
        approve_project: args.approve_project,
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
