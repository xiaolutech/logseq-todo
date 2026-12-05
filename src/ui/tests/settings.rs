//! The settings window: what it offers, and that changing a choice reaches the app.

use gpui::{point, size};

use super::*;
use crate::ui::settings_window::SettingsView;

/// A main window with its app, and a second window rooted on the settings view.
fn settings_window(
    cx: &mut gpui::TestAppContext,
) -> (
    Entity<TodoApp>,
    Entity<SettingsView>,
    gpui::VisualTestContext,
) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, _main) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });
    let weak = app.downgrade();
    let (view, mut window) =
        window_view(cx, |window, cx| SettingsView::new(weak, locale, window, cx));
    window.draw(point(px(0.), px(0.)), size(px(660.), px(620.)), |_, _| {
        view.clone().into_element()
    });
    (app, view, window)
}

#[gpui::test]
fn the_settings_window_shows_every_persisted_choice(cx: &mut gpui::TestAppContext) {
    let (_app, _view, mut window) = settings_window(cx);

    assert!(window.debug_bounds("settings-window").is_some());
    for id in [
        "settings-theme-light",
        "settings-theme-dark",
        "settings-theme-system",
        "settings-density-comfortable",
        "settings-density-compact",
        "settings-mcp-enabled",
        "settings-graph-actions",
        "settings-update-actions",
        "settings-rescan-graph",
        "settings-version",
    ] {
        assert!(
            window.debug_bounds(id).is_some(),
            "{id} is missing from the settings window"
        );
    }
}

#[gpui::test]
fn choosing_a_theme_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, _view, mut window) = settings_window(cx);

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
    let (app, _view, mut window) = settings_window(cx);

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
    let (app, _view, mut window) = settings_window(cx);

    let toggle = window.debug_bounds("settings-mcp-enabled").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).config.mcp.enabled));
}

#[gpui::test]
fn opening_settings_from_the_main_window_does_not_panic(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (view, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });

    // The menu opens Settings from inside the main view's update, which leases it; a window built
    // there must not read the leased entity.
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.open_settings(window, cx));
    });
    cx.run_until_parked();

    assert_eq!(cx.windows().len(), 2, "the settings window is open");
}

#[gpui::test]
fn the_settings_gear_opens_the_window_in_one_click(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (_app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });

    let gear = window.debug_bounds("settings").expect("the gear");
    window.simulate_click(gear.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    assert_eq!(cx.windows().len(), 2, "the gear opens settings directly");
}

#[gpui::test]
fn one_instance_does_not_write_away_another_instances_settings(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("config.json");
    Config::default().save_to(&file).unwrap();
    let locale = Locale::resolve(None);

    // The first instance switches to dark and saves.
    let (first, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(
            locale,
            fixture_clock,
            Config::load_from(&file),
            Some(file.clone()),
            window,
            cx,
        )
    });
    window.update(|window, cx| {
        first.update(cx, |app, cx| app.set_theme(Theme::Dark, window, cx));
    });

    // A second instance, holding the settings it read before that, changes only the density.
    let (second, mut other) = window_view(cx, |window, cx| {
        TodoApp::with_config(
            locale,
            fixture_clock,
            Config::default(),
            Some(file.clone()),
            window,
            cx,
        )
    });
    other.update(|_, cx| {
        second.update(cx, |app, cx| app.set_density(Density::Compact, cx));
    });

    let on_disk = Config::load_from(&file);
    assert_eq!(
        on_disk.theme,
        Theme::Dark,
        "the first instance's theme survives"
    );
    assert_eq!(on_disk.density, Density::Compact);
}
