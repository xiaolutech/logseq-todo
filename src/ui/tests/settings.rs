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
    &mut gpui::VisualTestContext,
) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, _main) = cx.add_window_view(|window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });
    let weak = app.downgrade();
    let (view, window) =
        cx.add_window_view(|window, cx| SettingsView::new(weak, locale, window, cx));
    window.draw(point(px(0.), px(0.)), size(px(660.), px(620.)), |_, _| {
        view.clone().into_element()
    });
    (app, view, window)
}

#[gpui::test]
fn the_settings_window_shows_every_persisted_choice(cx: &mut gpui::TestAppContext) {
    let (_app, _view, window) = settings_window(cx);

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
    ] {
        assert!(
            window.debug_bounds(id).is_some(),
            "{id} is missing from the settings window"
        );
    }
}

#[gpui::test]
fn choosing_a_theme_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, _view, window) = settings_window(cx);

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
    let (app, _view, window) = settings_window(cx);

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
    let (app, _view, window) = settings_window(cx);

    let toggle = window.debug_bounds("settings-mcp-enabled").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).config.mcp.enabled));
}
