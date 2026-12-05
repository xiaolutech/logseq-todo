//! The navigation components emit their own narrow events without an app behind them.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyElement, Context, IntoElement, Modifiers, Render, Window, div, point, prelude::*, px, size,
};
use gpui_component::input::InputState;
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{Tag, View};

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
fn sidebar_reports_navigation_graph_choice_and_shortcut_disclosure(cx: &mut gpui::TestAppContext) {
    let (events, on_event) = recorder();
    let window = draw(cx, move |_, _| {
        Sidebar {
            compact_header: false,
            locale: Locale::resolve(None),
            palette: Palette::new(false),
            selected: View::Today,
            graph: None,
            views: vec![
                NavEntry {
                    view: View::Today,
                    count: Some(2),
                },
                NavEntry {
                    view: View::Calendar,
                    count: None,
                },
            ],
            statuses: vec![NavEntry {
                view: View::Status(TaskMarker::Done),
                count: Some(1),
            }],
            shortcuts: Vec::new(),
            show_shortcuts: false,
            settings: div().into_any_element(),
            on_event: on_event.clone(),
        }
        .into_any_element()
    });
    for selector in [
        View::Calendar.label(),
        View::Status(TaskMarker::Done).label(),
        "open-graph",
    ] {
        let bounds = window.debug_bounds(selector).unwrap();
        window.simulate_click(bounds.center(), Modifiers::default());
    }
    let legend = window.debug_bounds("shortcuts").unwrap();
    window.simulate_click(
        legend.origin + point(legend.size.width / 2., px(32.)),
        Modifiers::default(),
    );
    let events = events.borrow();
    assert!(matches!(
        events.as_slice(),
        [
            SidebarEvent::Navigate(View::Calendar),
            SidebarEvent::Navigate(View::Status(TaskMarker::Done)),
            SidebarEvent::ChooseGraph,
            SidebarEvent::ToggleShortcuts,
        ]
    ));
}

#[gpui::test]
fn sidebar_brand_leaves_the_version_to_settings(cx: &mut gpui::TestAppContext) {
    let (_, on_event) = recorder();
    let window = draw(cx, move |_, _| {
        Sidebar {
            compact_header: false,
            locale: Locale::resolve(None),
            palette: Palette::new(false),
            selected: View::Today,
            graph: None,
            views: Vec::new(),
            statuses: Vec::new(),
            shortcuts: Vec::new(),
            show_shortcuts: false,
            settings: div().into_any_element(),
            on_event: on_event.clone(),
        }
        .into_any_element()
    });
    assert!(
        window.debug_bounds("app-version").is_none(),
        "the version belongs to the settings window, not the rail"
    );
}

#[gpui::test]
fn the_filter_row_controls_share_one_height(cx: &mut gpui::TestAppContext) {
    let (_, on_tag) = recorder::<Option<Tag>>();
    let input = Rc::new(RefCell::new(None));
    let window = draw(cx, {
        let input = input.clone();
        move |window, cx| {
            let input = input
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| InputState::new(window, cx)))
                .clone();
            FilterBar {
                input,
                selected: None,
                tags: Vec::new(),
                compact: true,
                dark: false,
                locale: Locale::resolve(None),
                palette: Palette::new(false),
                on_tag: on_tag.clone(),
                on_theme: EventHandler::new(|(), _, _| {}),
            }
            .into_any_element()
        }
    });
    let search = window.debug_bounds("toolbar-search").expect("search");
    let tag = window.debug_bounds("toolbar-tag").expect("tag filter");
    let theme = window.debug_bounds("toolbar-theme").expect("theme toggle");
    assert_eq!(search.size.height, tag.size.height, "search and tag align");
    assert_eq!(
        search.size.height, theme.size.height,
        "search and theme align"
    );
    assert_eq!(tag.right(), theme.left() - px(8.), "one 8pt gap");
}

#[gpui::test]
fn filter_bar_clears_only_the_tag(cx: &mut gpui::TestAppContext) {
    let (events, on_tag) = recorder::<Option<Tag>>();
    let input = Rc::new(RefCell::new(None));
    let window = draw(cx, {
        let input = input.clone();
        move |window, cx| {
            let input = input
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| InputState::new(window, cx)))
                .clone();
            let tag = Tag {
                name: "Client".into(),
                key: "client".into(),
            };
            FilterBar {
                input,
                selected: Some(tag.clone()),
                tags: vec![tag],
                compact: true,
                dark: false,
                locale: Locale::resolve(None),
                palette: Palette::new(false),
                on_tag: on_tag.clone(),
                on_theme: EventHandler::new(|(), _, _| {}),
            }
            .into_any_element()
        }
    });
    let bounds = window.debug_bounds("clear-tag-filter").unwrap();
    window.simulate_click(bounds.center(), Modifiers::default());
    assert!(matches!(events.borrow().as_slice(), [None]));
}
