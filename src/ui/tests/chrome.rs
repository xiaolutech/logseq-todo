//! Where the app's own content starts inside the window.
//!
//! The window's chrome is the platform's on Windows and the app's 34px strip on macOS. Everything
//! below it should begin at the same inset on every platform: the rail used to pad itself with a
//! second titlebar's worth of space (48px) on Windows, which read as a blank block under the
//! native caption.

use super::*;
use crate::ui::appearance::MACOS_TITLEBAR;
use crate::ui::theme::Tokens;

/// The first row of the rail, measured from the top of the app's content area rather than the top
/// of the window, so the platform's own chrome does not count.
fn top_inset(bounds: gpui::Bounds<gpui::Pixels>) -> gpui::Pixels {
    bounds.top()
        - if MACOS_TITLEBAR {
            Tokens::TITLEBAR_HEIGHT
        } else {
            px(0.)
        }
}

#[gpui::test]
fn the_rail_starts_where_the_page_does(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, mut window) = open_rooted_graph(cx, "- TODO One\n");
    let rail = window.debug_bounds("open-graph").expect("the graph row");
    assert_eq!(
        top_inset(rail),
        Tokens::SPACE_8,
        "the rail's first row sits under the window's chrome, not a titlebar further down"
    );
}

#[gpui::test]
fn the_calendar_starts_where_the_page_does(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_rooted_graph(cx, "- TODO One\n");
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Calendar, window, cx));
    });
    window.run_until_parked();
    let page = window
        .debug_bounds("calendar-body")
        .expect("the calendar page");
    assert_eq!(
        top_inset(page),
        px(20.),
        "the calendar keeps one top inset on every platform"
    );
}
