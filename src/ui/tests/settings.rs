//! The settings page: what it offers, that a choice reaches the app, and that it is a page of the
//! window rather than a second window.

use super::*;

/// A window with its app, settings open. There is one window: the page has no window of its own.
fn settings_page(cx: &mut gpui::TestAppContext) -> (Entity<TodoApp>, gpui::VisualTestContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    (app, window)
}

#[gpui::test]
fn the_settings_page_shows_every_persisted_choice(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = settings_page(cx);

    assert!(window.debug_bounds("settings-page").is_some());
    for id in [
        "settings-theme-light",
        "settings-theme-dark",
        "settings-theme-system",
        "settings-density-comfortable",
        "settings-density-compact",
        "settings-language-en",
        "settings-mcp-enabled",
        "settings-graph-actions",
        "settings-update-actions",
        "settings-rescan-graph",
        "settings-version",
    ] {
        assert!(
            window.debug_bounds(id).is_some(),
            "{id} is missing from the settings page"
        );
    }
}

#[gpui::test]
fn choosing_a_theme_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let dark = window.debug_bounds("settings-theme-dark").unwrap();
    window.simulate_click(dark.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.theme, Theme::Dark);
        assert!(app.read(cx).dark);
    });
}

#[gpui::test]
fn choosing_a_density_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let compact = window.debug_bounds("settings-density-compact").unwrap();
    window.simulate_click(compact.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.density, Density::Compact);
        assert!(app.read(cx).compact);
    });
}

#[gpui::test]
fn switching_mcp_off_reaches_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let toggle = window.debug_bounds("settings-mcp-enabled").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).config.mcp.enabled));
}

#[gpui::test]
fn the_gear_opens_the_page_without_opening_a_window(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });

    let gear = window.debug_bounds("settings").expect("the gear");
    window.simulate_click(gear.center(), gpui::Modifiers::default());
    window.run_until_parked();

    assert_eq!(cx.windows().len(), 1, "settings is a page, not a window");
    window.update(|_, cx| assert!(app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_some());

    // The same control closes it again.
    let gear = window.debug_bounds("settings").expect("the gear");
    window.simulate_click(gear.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
}

#[gpui::test]
fn escape_returns_to_the_list(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    window.simulate_keystrokes("escape");
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
    assert!(
        window.debug_bounds("task-list-viewport").is_some(),
        "the list is back"
    );
}

#[gpui::test]
fn a_view_in_the_rail_leaves_the_settings_page(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let today = window.debug_bounds("Today").expect("the Today view");
    window.simulate_click(today.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
}

#[gpui::test]
fn a_failed_write_is_said_on_the_page_and_can_be_dismissed(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.error = Some("Could not save settings: the folder is read-only".to_owned());
            cx.notify();
        });
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-error").is_some(),
        "a write that failed is invisible on the page that caused it"
    );
    // The running app keeps the new value; only the message says the file did not take it.
    assert!(window.debug_bounds("settings-theme-dark").is_some());

    let dismiss = window.debug_bounds("dismiss-settings-error").unwrap();
    window.simulate_click(dismiss.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(app.read(cx).error.is_none()));
    assert!(window.debug_bounds("settings-error").is_none());
}

/// The graph section names the graph the window has open, not only the one pinned for startup:
/// opening a graph never wrote the startup pin, so the page used to say "None chosen" beside an
/// open graph.
#[gpui::test]
fn the_graph_section_names_the_open_graph_and_pins_it(cx: &mut gpui::TestAppContext) {
    let (_graph, app, mut window) = open_graph(cx, &durable_page("alpha"));
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-graph-open").is_some(),
        "the open graph is not named on the page"
    );
    assert!(
        window.debug_bounds("settings-graph-none").is_none(),
        "the page still says no graph is open"
    );
    assert!(
        window.debug_bounds("settings-graph-startup-last").is_some(),
        "nothing is pinned, so startup opens the last graph"
    );

    let pin = window.debug_bounds("settings-graph-pin").unwrap();
    window.simulate_click(pin.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(
            app.config.default_graph.as_deref(),
            app.root.as_deref(),
            "the pin is the graph the window has open"
        );
    });
    assert!(
        window.debug_bounds("settings-graph-pinned").is_some(),
        "the pinned graph is not shown after pinning"
    );
}

/// A check started on the settings page is answered on it; the list's banner is behind the page,
/// so a person who asked there would otherwise see nothing.
#[gpui::test]
fn a_check_started_on_the_settings_page_is_answered_there(cx: &mut gpui::TestAppContext) {
    use crate::ui::updates::Status;

    let (app, mut window) = settings_page(cx);
    assert!(
        window.debug_bounds("settings-update-notice").is_none(),
        "an idle check has nothing to say"
    );

    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.updates.status = Status::Current;
            cx.notify();
        });
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-update-notice").is_some(),
        "the answer to the check is not on the page that asked"
    );
}
