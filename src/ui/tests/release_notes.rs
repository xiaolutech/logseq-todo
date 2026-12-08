//! The release notes page: what it lists, and how it is reached and left.

use super::*;

fn settings_open(cx: &mut gpui::TestAppContext) -> (Entity<TodoApp>, gpui::VisualTestContext) {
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

fn notes_open(cx: &mut gpui::TestAppContext) -> (Entity<TodoApp>, gpui::VisualTestContext) {
    let (app, mut window) = settings_open(cx);
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_release_notes(window, cx));
    });
    window.run_until_parked();
    (app, window)
}

#[gpui::test]
fn the_page_lists_the_running_version_and_its_history(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = notes_open(cx);

    assert!(window.debug_bounds("release-notes-page").is_some());
    let history = crate::update::changelog();
    assert!(
        history
            .iter()
            .any(|release| release.version.to_string() == crate::update::VERSION),
        "the running version is not in the history"
    );
    assert!(history.len() > 1, "there is no older version to show");
}

#[gpui::test]
fn the_settings_page_opens_the_notes_and_the_notes_return_to_it(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = settings_open(cx);

    let link = window
        .debug_bounds("settings-release-notes")
        .expect("the entry");
    window.simulate_click(link.center(), gpui::Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("release-notes-page").is_some());

    let back = window
        .debug_bounds("release-notes-back")
        .expect("the way back");
    window.simulate_click(back.center(), gpui::Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("settings-page").is_some());
}

#[gpui::test]
fn escape_climbs_from_the_notes_to_settings_to_the_list(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = notes_open(cx);

    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("settings-page").is_some());
    assert!(window.debug_bounds("release-notes-page").is_none());

    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(app.read(cx).surface.is_none()));
    assert!(window.debug_bounds("settings-page").is_none());
    assert!(window.debug_bounds("task-list-viewport").is_some());
}

#[gpui::test]
fn the_rail_closes_the_notes(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = notes_open(cx);

    let today = window.debug_bounds("Today").expect("the Today view");
    window.simulate_click(today.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(app.read(cx).surface.is_none()));
    assert!(window.debug_bounds("release-notes-page").is_none());
}
