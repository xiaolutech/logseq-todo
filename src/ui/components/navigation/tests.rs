//! The navigation components emit their own narrow events without an app behind them.

use std::{cell::RefCell, rc::Rc};

use gpui::{AnyElement, Context, IntoElement, Modifiers, Render, Window, div, point, px, size};
use logseq_todo::tasks::View;

use super::*;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;

type Content = dyn Fn(&mut Window, &mut Context<Host>) -> AnyElement;

struct Host(Box<Content>);

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

fn recorder<E: Clone + 'static>() -> (Rc<RefCell<Vec<E>>>, EventHandler<E>) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    (
        events,
        EventHandler::new(move |event, _, _| sink.borrow_mut().push(event)),
    )
}

fn draw(
    cx: &mut gpui::TestAppContext,
    render: impl Fn(&mut Window, &mut Context<Host>) -> AnyElement + 'static,
) -> &mut gpui::VisualTestContext {
    cx.update(gpui_component::init);
    let (host, window) = cx.add_window_view(|_, _| Host(Box::new(render)));
    window.draw(point(px(0.), px(0.)), size(px(860.), px(550.)), |_, _| {
        host.clone().into_element()
    });
    window
}

#[gpui::test]
fn sidebar_places_completed_above_the_footer_and_opens_shortcuts(cx: &mut gpui::TestAppContext) {
    let (events, on_event) = recorder();
    let window = draw(cx, move |_, _| {
        Sidebar {
            locale: Locale::resolve(None),
            palette: Palette::new(false),
            selected: Some(View::Today),
            graph: None,
            cards: None,
            overdue: 1,
            views: vec![
                NavEntry {
                    view: View::Today,
                    count: Some(2),
                },
                NavEntry {
                    view: View::Upcoming,
                    count: Some(0),
                },
            ],
            shortcuts: Vec::new(),
            settings: div().into_any_element(),
            on_event: on_event.clone(),
        }
        .into_any_element()
    });
    let completed = window.debug_bounds(View::Completed.label()).unwrap();
    let calendar = window.debug_bounds(View::Calendar.label()).unwrap();
    assert!(completed.bottom() <= calendar.top());
    assert!(window.debug_bounds("overdue-badge").is_some());
    assert!(window.debug_bounds("Today-count").is_some());
    for selector in [
        "Overdue",
        "DONE",
        "Upcoming-count",
        "Completed-count",
        "nav-cards",
    ] {
        assert!(window.debug_bounds(selector).is_none(), "{selector}");
    }
    for selector in [
        View::Calendar.label(),
        View::Completed.label(),
        "open-graph",
    ] {
        let bounds = window.debug_bounds(selector).unwrap();
        window.simulate_click(bounds.center(), Modifiers::default());
    }
    assert!(window.debug_bounds("shortcuts-overlay").is_none());
    let trigger = window.debug_bounds("shortcuts-toggle").unwrap();
    window.simulate_click(trigger.center(), Modifiers::default());
    window.update(|window, cx| window.draw(cx).clear(cx));
    let overlay = window.debug_bounds("shortcuts-overlay").unwrap();
    assert!(overlay.bottom() <= trigger.top());
    window.simulate_click(point(px(360.), px(300.)), Modifiers::default());
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(window.debug_bounds("shortcuts-overlay").is_none());
    let events = events.borrow();
    assert!(matches!(
        events.as_slice(),
        [
            SidebarEvent::Navigate(View::Calendar),
            SidebarEvent::Navigate(View::Completed),
            SidebarEvent::ChooseGraph,
        ]
    ));
}

#[gpui::test]
fn sidebar_brand_leaves_the_version_to_settings(cx: &mut gpui::TestAppContext) {
    let (_, on_event) = recorder();
    let window = draw(cx, move |_, _| {
        Sidebar {
            locale: Locale::resolve(None),
            palette: Palette::new(false),
            selected: Some(View::Today),
            graph: None,
            cards: None,
            views: Vec::new(),
            overdue: 0,
            shortcuts: Vec::new(),
            settings: div().into_any_element(),
            on_event: on_event.clone(),
        }
        .into_any_element()
    });
    assert!(window.debug_bounds("overdue-badge").is_none());
    assert!(
        window.debug_bounds("app-version").is_none(),
        "the version belongs to the settings window, not the rail"
    );
}
