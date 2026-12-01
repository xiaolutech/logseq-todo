mod locale;
mod ui;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

fn main() {
    let initial = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("LOGSEQ_GRAPH"))
        .map(PathBuf::from);

    Application::new().run(move |cx: &mut App| {
        let locale = locale::Locale::load();
        gpui_component::init(cx);
        gpui_component::set_locale(locale.code());
        let bounds = Bounds::centered(None, size(px(1120.), px(740.)), cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(860.), px(550.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Logseq Todo".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| {
                    let mut app = ui::TodoApp::new(locale, window, cx);
                    if let Some(path) = initial {
                        app.open(path, cx);
                    }
                    app
                });
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            },
        );
        match window {
            Ok(_) => cx.activate(true),
            Err(error) => {
                eprintln!(
                    "{}",
                    locale.error("Cannot open Logseq Todo", "无法打开 Logseq Todo", error)
                );
                cx.quit();
            }
        }
    });
}
