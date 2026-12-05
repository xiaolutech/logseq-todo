//! The two loading states: a graph's first read, and work on a graph that is already open.

use gpui::{IntoElement as _, point, size};

use super::*;

fn draw(view: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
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
