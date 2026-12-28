#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod last_graph;
mod locale;
mod ui;
mod update;

use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    path::PathBuf,
};

use gpui::{
    App, AppContext, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};

/// The sidebar's brand icon: the packaging artwork, so the app and its bundle show one logo.
pub(crate) const BRAND_ICON: &str = "icons/app-icon.svg";

/// The application menu's commands. They belong to the process, not to a view: macOS draws one
/// menu bar for the app, and the window it acts on is whichever one is in front.
#[cfg(any(test, target_os = "macos"))]
pub(crate) mod app_menu {
    gpui::actions!(app_menu, [Quit, OpenSettings, OpenAbout]);
}

/// Install the menu bar: the app menu only. Edit and Window menus are deliberately absent until
/// their actions exist — a menu item whose action no view handles is a dead key.
#[cfg(target_os = "macos")]
fn install_menu(cx: &mut App, locale: locale::Locale) {
    use gpui::{KeyBinding, Menu, MenuItem, SystemMenuType};

    // A menu item's shortcut is looked up in the keymap, so an unbound command shows no ⌘ key.
    cx.bind_keys([
        KeyBinding::new("cmd-q", app_menu::Quit, None),
        KeyBinding::new("cmd-,", app_menu::OpenSettings, None),
    ]);
    // The commands themselves are handled in `ui::init`: a menu click arrives while the menu, not
    // the window, holds the keyboard, so they resolve the window themselves.

    let name = locale.text("app-name");
    cx.set_menus([Menu::new(name.clone()).items([
        MenuItem::action(locale.text("about-title"), app_menu::OpenAbout),
        MenuItem::separator(),
        MenuItem::action(locale.text("settings-open"), app_menu::OpenSettings),
        MenuItem::separator(),
        MenuItem::os_submenu(locale.text("services"), SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(locale.variable("quit-app", "name", name), app_menu::Quit),
    ])]);
}

struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_ICON {
            return Ok(Some(Cow::Borrowed(
                include_bytes!("../packaging/icon.svg").as_slice(),
            )));
        }
        if path == "icons/flag-ghost.svg" {
            return Ok(Some(Cow::Borrowed(
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="3 3" d="M5 22V3m0 1c5-5 9 5 15 0v12c-6 5-10-5-15 0"/></svg>"#.as_slice(),
            )));
        }
        let icon = match path {
            "icons/arrow-left.svg" => "M20 12H4m7-7-7 7 7 7",
            "icons/arrow-right.svg" => "M4 12h16m-7-7 7 7-7 7",
            "icons/calendar.svg" => "M3 5h18v16H3zM3 10h18M8 3v4m8-4v4",
            "icons/clock.svg" => "M21 12a9 9 0 1 0-18 0 9 9 0 1 0 18 0zM12 7v5l3 2",
            "icons/status.svg" => {
                "M21 12a9 9 0 1 0-18 0 9 9 0 1 0 18 0zM14 12a2 2 0 1 0-4 0 2 2 0 1 0 4 0z"
            }
            "icons/check.svg" => "m5 12 4 4L19 6",
            "icons/settings.svg" => {
                "M9 3h6l.7 3 2.6-.9 3 5.2-2.3 1.7 2.3 1.7-3 5.2-2.6-.9-.7 3H9l-.7-3-2.6.9-3-5.2L5 12l-2.3-1.7 3-5.2 2.6.9zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6"
            }
            "icons/sunrise.svg" => {
                "M12 2v2m-7 5 1.5 1.5M19 9l-1.5 1.5M2 18h20M2 22h20M7 18a5 5 0 0 1 10 0"
            }
            "icons/circle-alert.svg" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm0 5v4m0 4h.01",
            "icons/lightbulb.svg" => "M9 18h6m-5 3h4M9 15v-1a6 6 0 1 1 6 0v1z",
            "icons/flame.svg" => {
                "M12 21a6 6 0 0 0 6-6c0-4-2-6-4-8a4 4 0 0 1-2 4c1-4-1-7-3-9 1 5-3 8-3 13a6 6 0 0 0 6 6z"
            }
            "icons/triangle-alert.svg" => "M12 4 2 20h20L12 4zm0 6v4m0 3h.01",
            "icons/calendar-clock.svg" => {
                "M11 21H3V5h18v7M3 10h18M8 3v4m8-4v4m1 6a4 4 0 1 0 0 8 4 4 0 0 0 0-8zm0 2v2h1"
            }
            "icons/file-text.svg" => "M13 2H5v20h14V8zm0 0v6h6M8 13h8m-8 4h8",
            "icons/flag.svg" => "M5 22V3m0 1c5-5 9 5 15 0v12c-6 5-10-5-15 0",
            // Two arrows chasing each other: "this comes back", without borrowing the
            // calendar's meaning (a date) or the flag's (a deadline).
            "icons/repeat.svg" => {
                "M4 12a6 6 0 0 1 10.4-4.2M12.6 4.6h2.8v2.8M20 12a6 6 0 0 1-10.4 4.2M11.4 19.4H8.6v-2.8"
            }
            "icons/pencil.svg" => "M12 20h9m-4.5-16.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z",
            "icons/pin.svg" => "M12 17v5m-5-5h10v-2l-2-2V5h2V3H7v2h2v8l-2 2z",
            "icons/search.svg" => "M21 21l-4.35-4.35M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0z",
            "icons/eye.svg" => {
                "M2 12c3-5 6-7 10-7s7 2 10 7c-3 5-6 7-10 7s-7-2-10-7zm13 0a3 3 0 1 0-6 0 3 3 0 0 0 6 0z"
            }
            "icons/eye-off.svg" => {
                "m3 3 18 18M9 5.4a9 9 0 0 1 3-.4c4 0 7 2 10 7a17 17 0 0 1-3 4M6 6.8c-1.5 1.2-2.8 2.9-4 5.2 3 5 6 7 10 7 1.5 0 3-.3 4.2-.9"
            }
            "icons/inbox.svg" => "M3 13l3-8h12l3 8v6H3zm0 0h5l2 3h4l2-3h5",
            "icons/archive.svg" => "M3 4h18v5H3zm2 5v11h14V9m-9 4h4",
            "icons/folder-open.svg" => "M3 18V6h6l2 2h9v3m-17 7h16l3-7H6z",
            "icons/chevron-right.svg" => "m9 5 7 7-7 7",
            "icons/chevron-left.svg" => "m15 5-7 7 7 7",
            "icons/chevron-down.svg" => "m5 9 7 7 7-7",
            "icons/maximize-2.svg" => "M15 3h6v6M21 3l-7 7M3 15v6h6M3 21l7-7",
            "icons/panel-right.svg" => "M3 4h18v16H3zM15 4v16",
            "icons/sun.svg" => {
                "M12 1v2m0 18v2M1 12h2m18 0h2M4 4l2 2m12 12 2 2m0-16-2 2M6 18l-2 2m8-13a5 5 0 1 0 0 10 5 5 0 0 0 0-10z"
            }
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

fn titlebar_options(locale: locale::Locale, macos: bool) -> TitlebarOptions {
    if macos {
        TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.), px(9.))),
        }
    } else {
        TitlebarOptions {
            title: Some(locale.text("app-name").into()),
            ..Default::default()
        }
    }
}

/// Serve the MCP tools over stdio for a graph no window has to open.
///
/// This is what an MCP client starts instead of the app (ADR-0014): one command, no socket, no
/// endpoint file. Returns the process exit code.
fn mcp_serve(mut args: impl Iterator<Item = OsString>) -> i32 {
    let mut explicit = None;
    while let Some(argument) = args.next() {
        let text = argument.to_string_lossy().into_owned();
        match text.as_str() {
            "--graph" => match args.next() {
                Some(path) => explicit = Some(PathBuf::from(path)),
                None => {
                    eprintln!("--graph needs a path");
                    return 2;
                }
            },
            _ => match text.strip_prefix("--graph=") {
                Some(path) => explicit = Some(PathBuf::from(path)),
                None => {
                    eprintln!("Unknown argument for --mcp-serve: {text}");
                    return 2;
                }
            },
        }
    }
    let config = logseq_todo::config::Config::load();
    let named = explicit.or_else(|| std::env::var_os("LOGSEQ_GRAPH").map(PathBuf::from));
    // A graph the user named is the one to serve; without one, a running app answers for itself.
    let prefer_app = named.is_none();
    let graph = named
        .or_else(|| config.default_graph.filter(|path| path.is_dir()))
        .or_else(last_graph::load);
    let Some(graph) = graph else {
        eprintln!(
            "No graph to serve. Pass --graph <path>, set LOGSEQ_GRAPH, or open a graph in Logseq Todo once."
        );
        return 2;
    };
    match logseq_todo::mcp::run_stdio(&graph, prefer_app) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("logseq-todo --mcp-serve: {error:#}");
            1
        }
    }
}

fn print_usage() {
    println!(
        "logseq-todo {}\n\
         \n\
         Usage:\n\
         \x20 logseq-todo [GRAPH]           open the app, optionally on GRAPH\n\
         \x20 logseq-todo --mcp-serve [--graph GRAPH]\n\
         \x20                              serve MCP over stdio, no window; the graph falls back to\n\
         \x20                              LOGSEQ_GRAPH, the default graph, then the last one opened\n\
         \x20 logseq-todo --mcp-stdio      relay stdio to the running app's MCP server\n\
         \x20 logseq-todo --help           this text",
        logseq_todo::VERSION
    );
}

fn main() {
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(OsStr::to_str)
    {
        Some("--mcp-stdio") => {
            logseq_todo::mcp::bridge();
            return;
        }
        Some("--mcp-serve") => {
            std::process::exit(mcp_serve(std::env::args_os().skip(2)));
        }
        Some("--help" | "-h") => {
            print_usage();
            return;
        }
        _ => {}
    }
    // Held until the process ends; the dev server takes it exclusively while it owns the graphs.
    let _claim = match logseq_todo::mcp::claim(false) {
        Ok(Some(claim)) => Some(claim),
        Ok(None) => {
            eprintln!("The MCP dev server is running — stop it before starting Logseq Todo");
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("Cannot check for the MCP dev server: {error:#}");
            None
        }
    };
    let config = logseq_todo::config::Config::load();
    // Held until the process exits so Sentry can drain queued diagnostic events.
    let _telemetry = logseq_todo::telemetry::init(config.telemetry);
    let initial = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("LOGSEQ_GRAPH"))
        .map(PathBuf::from)
        .or_else(|| config.default_graph.clone().filter(|path| path.is_dir()))
        .or_else(last_graph::load);

    gpui_platform::application()
        .with_assets(Icons)
        .run(move |cx: &mut App| {
            let locale = locale::Locale::resolve(config.language.as_deref());
            gpui_component::init(cx);
            ui::init(cx);
            gpui_component::set_locale(locale.code());
            #[cfg(target_os = "macos")]
            install_menu(cx, locale);
            let bounds = Bounds::centered(None, size(px(1120.), px(740.)), cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(860.), px(550.))),
                    titlebar: Some(titlebar_options(locale, cfg!(target_os = "macos"))),
                    app_owns_titlebar_drag: cfg!(target_os = "macos"),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| {
                        let mut app = ui::TodoApp::new(locale, config.clone(), window, cx);
                        app.updates_on_startup(cx);
                        if let Some(path) = initial {
                            app.open(path, window, cx);
                        }
                        app
                    });
                    cx.new(|cx| gpui_component::Root::new(view, window, cx))
                },
            );
            // Opening a window is asynchronous: the task must outlive this closure or the
            // request is cancelled before the window appears.
            let failure = locale;
            cx.spawn(async move |cx| match window.await {
                Ok(handle) => cx.update(|cx| {
                    // The settings window holds a weak view onto this one. Once this window is
                    // gone its controls could only fail, so it closes with its owner.
                    let main = handle.window_id();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == main {
                            for other in cx.windows() {
                                let _ = other.update(cx, |_, window, _| window.remove_window());
                            }
                        }
                    })
                    .detach();
                    cx.activate(true);
                }),
                Err(error) => cx.update(|cx| {
                    eprintln!("{}", failure.error("error-startup", error));
                    cx.quit();
                }),
            })
            .detach();
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brand_icon_is_the_packaging_artwork() {
        let bytes = Icons.load(BRAND_ICON).unwrap().expect("bundled brand icon");
        assert_eq!(&*bytes, include_bytes!("../packaging/icon.svg").as_slice());
        assert!(Icons.load("icons/missing.svg").unwrap().is_none());
    }

    #[test]
    fn only_macos_replaces_the_native_titlebar_background_and_title() {
        let locale = locale::Locale::resolve(None);
        let macos = titlebar_options(locale, true);
        assert!(macos.appears_transparent);
        assert!(macos.traffic_light_position.is_some());
        assert!(macos.title.is_none());

        let other = titlebar_options(locale, false);
        assert!(!other.appears_transparent);
        assert!(other.traffic_light_position.is_none());
        assert_eq!(other.title.unwrap().as_ref(), locale.text("app-name"));
    }
}
