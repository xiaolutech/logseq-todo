use std::path::PathBuf;

use gpui::{AnyElement, App, Div, IntoElement, RenderOnce, Window, div, img, prelude::*, px, rgb};
use gpui_component::{
    Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use logseq_todo::tasks::View;

use super::graph::GraphChoice;
use super::nav::{NavEntry, NavItem};
use super::shortcuts::{Shortcut, ShortcutLegend};
use crate::BRAND_ICON;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

#[derive(Clone)]
pub(in crate::ui) enum SidebarEvent {
    ChooseGraph,
    Navigate(View),
}

/// The navigation rail: graph choice, task views and footer tools.
#[derive(IntoElement)]
pub(in crate::ui) struct Sidebar {
    pub locale: Locale,
    pub palette: Palette,
    /// The view the rail marks as current; `None` while the settings page has the window.
    pub selected: Option<View>,
    pub graph: Option<PathBuf>,
    pub views: Vec<NavEntry>,
    pub overdue: usize,
    pub cards: Option<AnyElement>,
    pub shortcuts: Vec<Shortcut>,
    pub settings: AnyElement,
    pub on_event: EventHandler<SidebarEvent>,
}

impl Sidebar {
    /// The rail's surface without content, for chrome that must line up with it.
    pub(in crate::ui) fn frame(p: Palette) -> Div {
        div()
            .w(Tokens::SIDEBAR_WIDTH)
            .flex_shrink_0()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.rail_line))
    }

    fn footer(
        &self,
        cards: Option<AnyElement>,
        settings: AnyElement,
        shortcuts: ShortcutLegend,
    ) -> Div {
        let p = self.palette;
        let calendar_label = self.locale.view(View::Calendar);
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .mt_2()
            .pt_2()
            .border_t_1()
            .border_color(rgb(p.rail_line))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("nav-calendar")
                            .debug_selector(|| View::Calendar.label().into())
                            .small()
                            .ghost()
                            .selected(self.selected == Some(View::Calendar))
                            .icon(Icon::empty().path("icons/calendar.svg"))
                            .label(calendar_label)
                            .on_click(
                                self.on_event
                                    .listener(SidebarEvent::Navigate(View::Calendar)),
                            ),
                    )
                    .when_some(cards, |el, cards| el.child(cards)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl(Tokens::SPACE_10)
                    .child(img(BRAND_ICON).size(px(16.)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(Tokens::TEXT_SMALL)
                            .text_color(rgb(p.muted))
                            .child(self.locale.text("app-name")),
                    )
                    .child(shortcuts)
                    .child(settings),
            )
    }

    fn nav(&self, entry: NavEntry) -> NavItem {
        NavItem {
            entry,
            overdue: if entry.view == View::Today {
                self.overdue
            } else {
                0
            },
            selected: self.selected == Some(entry.view),
            locale: self.locale,
            palette: self.palette,
            on_select: self.on_event.map(SidebarEvent::Navigate),
        }
    }

    fn views(&self) -> impl IntoElement {
        div()
            .id("sidebar-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mt_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_full()
                    .children(self.views.iter().map(|&entry| self.nav(entry)))
                    .child(div().flex_1().min_h(Tokens::SPACE_8))
                    .child(self.nav(NavEntry {
                        view: View::Completed,
                        count: None,
                    })),
            )
    }
}

impl RenderOnce for Sidebar {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p) = (self.locale, self.palette);
        let settings = std::mem::replace(&mut self.settings, div().into_any_element());
        let graph = GraphChoice {
            graph: self.graph.take(),
            locale: lang,
            palette: p,
            on_choose: self.on_event.map(|()| SidebarEvent::ChooseGraph),
        };
        let cards = self.cards.take();
        let shortcuts = ShortcutLegend {
            shortcuts: std::mem::take(&mut self.shortcuts),
            locale: lang,
            palette: p,
        };
        let views = self.views();
        Self::frame(p)
            .h_full()
            .flex()
            .flex_col()
            .text_color(rgb(p.rail_ink))
            .px(Tokens::SPACE_10)
            .pt(Tokens::SPACE_8)
            .pb_3()
            .child(graph)
            .child(views)
            .child(self.footer(cards, settings, shortcuts))
    }
}
