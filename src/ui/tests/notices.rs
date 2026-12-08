//! The two loading states: a graph's first read, and work on a graph that is already open.

use gpui::{IntoElement as _, point, size};

use super::*;

fn draw(view: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
}

#[gpui::test]
fn available_update_notice_opens_the_release_notes_window(cx: &mut gpui::TestAppContext) {
    use crate::ui::updates::Status;
    use crate::update::Release;

    cx.update(gpui_component::init);
    let (view, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_clock(Locale::resolve(None), fixture_clock, window, cx)
    });
    for notes in [Some("### Added\n\n- Search tasks"), None] {
        window.update(|_, cx| {
            view.update(cx, |app, _| {
                app.updates.status = Status::Available(Release::with_notes_for_test(notes), false);
            });
        });
        draw(&view, &mut window);
        assert!(window.debug_bounds("pending-release-notes").is_none());
        assert!(window.debug_bounds("view-available-notes").is_some());
    }
    let open = window.debug_bounds("view-available-notes").unwrap();
    let main_window = window.update(|window, _| window.window_handle());
    window.simulate_click(open.center(), gpui::Modifiers::default());
    window.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    let mut notes = gpui::VisualTestContext::from_window(
        cx.windows()
            .into_iter()
            .find(|candidate| *candidate != main_window)
            .unwrap(),
        cx,
    );
    assert!(notes.debug_bounds("release-selected-99.0.0").is_some());
    assert!(notes.debug_bounds("install-from-release-notes").is_some());
    let current = notes
        .debug_bounds(concat!("release-version-", env!("CARGO_PKG_VERSION")))
        .unwrap();
    notes.simulate_click(current.center(), gpui::Modifiers::default());
    notes.run_until_parked();
    assert!(
        notes
            .debug_bounds(concat!("release-selected-", env!("CARGO_PKG_VERSION")))
            .is_some()
    );
    assert!(notes.debug_bounds("install-from-release-notes").is_none());
}

#[gpui::test]
fn dismissing_whats_new_remembers_the_installed_version(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("config.json");
    let settings = Config {
        last_seen_release_notes: Some("0.0.1".to_owned()),
        automatic_updates: false,
        ..Config::default()
    };
    settings.save_to(&file).unwrap();
    {
        let (_app, mut window) = window_view(cx, |window, cx| {
            TodoApp::with_config(
                Locale::resolve(None),
                fixture_clock,
                Config::load_from(&file),
                Some(file.clone()),
                window,
                cx,
            )
        });
        assert!(window.debug_bounds("installed-release-notes").is_none());
        assert!(window.debug_bounds("view-installed-notes").is_some());
        let dismiss = window.debug_bounds("dismiss-whats-new").unwrap();
        window.simulate_click(dismiss.center(), gpui::Modifiers::default());
        window.run_until_parked();
        assert!(window.debug_bounds("installed-release-notes").is_none());
        assert!(window.debug_bounds("view-installed-notes").is_none());
    }
    let saved = Config::load_from(&file);
    assert_eq!(
        saved.last_seen_release_notes.as_deref(),
        Some(crate::update::VERSION)
    );
    assert!(!saved.automatic_updates);
    let (_app, mut reopened) = window_view(cx, |window, cx| {
        TodoApp::with_config(
            Locale::resolve(None),
            fixture_clock,
            saved,
            Some(file),
            window,
            cx,
        )
    });
    assert!(reopened.debug_bounds("installed-release-notes").is_none());
    assert!(reopened.debug_bounds("view-installed-notes").is_none());
}

#[gpui::test]
fn an_edit_on_an_open_graph_never_looks_like_a_first_read(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (_graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Done))), cx);
            // The worker holds the store for as long as the command runs.
            assert!(app.in_flight);
            assert!(app.store.is_none());
        });
    });
    draw(&view, &mut window);
    assert!(
        window.debug_bounds("opening-graph").is_none(),
        "an edit on an open graph rendered the first-read block"
    );
    assert!(
        window.debug_bounds("graph-loading").is_none(),
        "an edit on an open graph showed a loading line that shifts the list"
    );
    window.run_until_parked();
    // Retire the undo toast before drawing again: an explicit `VisualTestContext::draw` clears the
    // element arena, and gpui re-prepares a deferred element (the toast) from that cleared arena on
    // the next draw, which panics. The toast has timed out by the time this frame is real anyway.
    window.update(|_, cx| view.update(cx, |app, _| app.undo = None));
    draw(&view, &mut window);
    assert!(window.debug_bounds("opening-graph").is_none());
    assert!(window.debug_bounds("graph-loading").is_none());
    assert_eq!(
        window.update(|_, cx| view.read(cx).tasks[0].status),
        TaskMarker::Done
    );
}

/// An edit on an open graph keeps every row where it was: nothing appears above the list while a
/// command runs, so the page never deforms and springs back.
#[gpui::test]
fn an_edit_on_an_open_graph_keeps_the_rows_in_place(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let before = window
        .debug_bounds("task-row-0")
        .expect("the first task row is on screen");
    window.update(|_, cx| view.update(cx, |app, _| app.in_flight = true));
    draw(&view, &mut window);
    let during = window
        .debug_bounds("task-row-0")
        .expect("the first task row is still on screen while a command runs");
    assert_eq!(
        before.origin.y, during.origin.y,
        "a command in flight pushed the task rows down"
    );
}

/// A graph that has not been read yet names itself instead of showing the empty state.
#[gpui::test]
fn the_first_read_names_the_graph_before_its_rows_arrive(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let (view, mut window) = window_view(cx, |window, cx| {
        let mut app = TodoApp::with_clock(Locale::resolve(None), fixture_clock, window, cx);
        app.opening = Some(PathBuf::from("/graphs/work"));
        app.in_flight = true;
        app
    });
    draw(&view, &mut window);
    assert!(window.debug_bounds("opening-graph").is_some());
    assert!(window.debug_bounds("graph-loading").is_none());
    assert!(window.debug_bounds("no-graph").is_none());
}
