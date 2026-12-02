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
    let (_graph, view, window) = open_graph(cx, &durable_page("alpha"));
    // What every command looks like from the render side: the worker holds the store.
    let store = window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.in_flight = true;
            app.store.take().unwrap()
        })
    });
    draw(&view, window);
    assert!(
        window.debug_bounds("opening-graph").is_none(),
        "an edit on an open graph rendered the first-read block"
    );
    assert!(
        window.debug_bounds("graph-loading").is_some(),
        "an edit on an open graph hid its loading line"
    );
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.store = Some(store);
            app.in_flight = false;
        });
    });
    draw(&view, window);
    assert!(window.debug_bounds("opening-graph").is_none());
    assert!(window.debug_bounds("graph-loading").is_none());
}

/// A graph that has not been read yet names itself instead of showing the empty state.
#[gpui::test]
fn the_first_read_names_the_graph_before_its_rows_arrive(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let (view, window) = cx.add_window_view(|window, cx| {
        let mut app = TodoApp::with_clock(Locale::load(), fixture_clock, window, cx);
        app.opening = Some(PathBuf::from("/graphs/work"));
        app.in_flight = true;
        app
    });
    draw(&view, window);
    assert!(window.debug_bounds("opening-graph").is_some());
    assert!(window.debug_bounds("graph-loading").is_none());
    assert!(window.debug_bounds("no-graph").is_none());
}
