mod app;
mod model;
mod rpc;

use gpui_kit::*;

fn main() {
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
