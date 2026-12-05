use std::path::PathBuf;

use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, RenderOnce, Window, div, img, prelude::*, px,
    rgb,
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
    ToggleShortcuts,
}

/// The navigation rail: brand and settings slot, graph choice, views, status views and shortcuts.
#[derive(IntoElement)]
pub(in crate::ui) struct Sidebar {
    pub locale: Locale,
    pub palette: Palette,
    pub selected: View,
    pub compact_header: bool,
    pub graph: Option<PathBuf>,
    pub views: Vec<NavEntry>,
    pub statuses: Vec<NavEntry>,
    pub shortcuts: Vec<Shortcut>,
    pub show_shortcuts: bool,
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

    fn brand(&self, settings: AnyElement) -> Div {
        let p = self.palette;
        div()
            .flex()
            .items_center()
            .min_h(px(32.))
            .gap_2()
            .px(px(10.))
            .child(img(BRAND_ICON).size(px(16.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(Tokens::TEXT_SMALL)
                            .text_color(rgb(p.muted))
                            .child(self.locale.text("app-name")),
                    )
                    .child(
                        div()
                            .debug_selector(|| "app-version".into())
                            .text_size(Tokens::TEXT_XSMALL)
                            .line_height(px(13.))
                            .text_color(rgb(p.faint))
                            .child(format!("v{}", logseq_todo::VERSION)),
                    ),
            )
            .child(settings)
    }

    fn nav(&self, entry: NavEntry) -> NavItem {
        NavItem {
            entry,
            selected: self.selected == entry.view,
            locale: self.locale,
            palette: self.palette,
            on_select: self.on_event.map(SidebarEvent::Navigate),
        }
    }

    fn views(&self) -> impl IntoElement {
        let p = self.palette;
        div()
            .id("sidebar-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mt_2()
            .children(self.views.iter().map(|&entry| self.nav(entry)))
            .when(!self.statuses.is_empty(), |el| {
                el.child(
                    div()
                        .mt_4()
                        .pt_1()
                        .mb(Tokens::SPACE_6)
                        .px(Tokens::SPACE_10)
                        .text_size(Tokens::TEXT_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.faint))
                        .child(self.locale.text("by-status")),
                )
                .children(self.statuses.iter().map(|&entry| self.nav(entry)))
            })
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
        let shortcuts = ShortcutLegend {
            shortcuts: std::mem::take(&mut self.shortcuts),
            expanded: self.show_shortcuts,
            locale: lang,
            palette: p,
            on_toggle: self.on_event.map(|()| SidebarEvent::ToggleShortcuts),
        };
        let views = self.views();
        Self::frame(p)
            .h_full()
            .flex()
            .flex_col()
            .text_color(rgb(p.rail_ink))
            .px(Tokens::SPACE_10)
            .pt_12()
            .pb_3()
            .when(self.compact_header, |el| el.pt_2())
            .child(graph)
            .child(views)
            .child(shortcuts)
            .child(self.brand(settings))
    }
}
