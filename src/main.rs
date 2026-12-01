mod locale;
mod ui;

use std::{borrow::Cow, path::PathBuf};

use gpui::{
    App, AppContext, Application, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};

struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let icon = match path {
            "icons/arrow-left.svg" => "M20 12H4m7-7-7 7 7 7",
            "icons/arrow-right.svg" => "M4 12h16m-7-7 7 7-7 7",
            "icons/calendar.svg" => "M3 5h18v16H3zM3 10h18M8 3v4m8-4v4",
            "icons/check.svg" => "m5 12 4 4L19 6",
            "icons/close.svg" => "m6 6 12 12M18 6 6 18",
            "icons/circle-x.svg" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm-3 6 6 6m0-6-6 6",
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="{icon}"/></svg>"#
        ).into_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    let initial = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("LOGSEQ_GRAPH"))
        .map(PathBuf::from);

    Application::new()
        .with_assets(Icons)
        .run(move |cx: &mut App| {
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
