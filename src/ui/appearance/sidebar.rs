use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Div, FontWeight, IntoElement, RenderOnce, Stateful, Window, div, prelude::*,
    px, rgb,
};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
};
use logseq_todo::tasks::View;

use super::MACOS_TITLEBAR;
use super::actions::{ViewAction, ViewActions};
use super::theme::{Palette, mixed_color};
use super::widgets::glyph;
use crate::locale::Locale;

#[derive(IntoElement)]
pub(super) struct SidebarView {
    pub locale: Locale,
    pub view: View,
    pub graph: Option<PathBuf>,
    pub planning: Vec<(View, usize)>,
    pub statuses: Vec<(View, usize)>,
    pub show_shortcuts: bool,
    pub palette: Palette,
    pub settings: AnyElement,
    pub actions: ViewActions,
}
impl RenderOnce for SidebarView {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.render_view()
    }
}
impl SidebarView {
    pub(super) fn frame(p: Palette) -> Div {
        div()
            .w(px(220.))
            .flex_shrink_0()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.rail_line))
    }

    fn render_view(self) -> Div {
        let p = self.palette;
        let graph = self.sidebar_graph(p);
        let views = self.sidebar_views(p);
        let shortcuts = self.sidebar_shortcuts(p);
        let brand = self.sidebar_brand(p).child(self.settings);
        Self::frame(p)
            .h_full()
            .flex()
            .flex_col()
            .text_color(rgb(p.rail_ink))
            .px_3()
            .py_6()
            .when(MACOS_TITLEBAR, |el| el.pt_2())
            .child(brand)
            .child(graph)
            .child(views)
            .child(shortcuts)
    }

    fn sidebar_brand(&self, p: Palette) -> Div {
        div()
            .flex()
            .items_center()
            .min_h(px(40.))
            .gap_3()
            .px(px(10.))
            .child(
                div()
                    .size(px(28.))
                    .rounded(px(8.))
                    .bg(rgb(p.blue))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph("icons/check.svg", 17., p.button_ink)),
            )
            .child(
                div().flex_1().min_w_0().child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.locale.text("app-name")),
                ),
            )
    }

    fn sidebar_graph(&self, p: Palette) -> Stateful<Div> {
        let lang = self.locale;
        let path = self.graph.as_ref().map_or_else(
            || lang.text("no-graph").to_owned(),
            |root| {
                let home = directories::BaseDirs::new();
                home.as_ref()
                    .and_then(|base| root.strip_prefix(base.home_dir()).ok())
                    .map_or_else(
                        || root.display().to_string(),
                        |path| Path::new("~").join(path).display().to_string(),
                    )
            },
        );
        let name = self
            .graph
            .as_ref()
            .and_then(|root| root.file_name())
            .map_or_else(
                || lang.text("no-graph"),
                |name| name.to_string_lossy().into_owned(),
            );
        div()
            .id("open-graph")
            .mx(px(4.))
            .mt_4()
            .px_2()
            .py_2()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(p.line))
            .hover(move |el| el.bg(rgb(p.hover)))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(11.))
            .text_color(rgb(p.muted))
            .cursor_pointer()
            .child(glyph("icons/folder-open.svg", 14., p.muted))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child("▾")
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(path.clone()).build(window, cx)
            })
            .on_click(self.actions.listener(ViewAction::ChooseGraph))
    }

    fn sidebar_views(&self, p: Palette) -> Stateful<Div> {
        let lang = self.locale;
        let statuses = &self.statuses;
        div()
            .id("sidebar-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mt_6()
            .children(
                self.planning
                    .iter()
                    .map(|&(view, count)| self.nav(view, count, p)),
            )
            .child(self.nav(View::Calendar, 0, p))
            .when(!statuses.is_empty(), |el| {
                el.child(
                    div()
                        .mt_6()
                        .pt_5()
                        .border_t_1()
                        .border_color(rgb(p.rail_line))
                        .mb(px(8.))
                        .px(px(10.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.faint))
                        .child(lang.text("by-status")),
                )
                .children(
                    statuses
                        .iter()
                        .copied()
                        .map(|(view, count)| self.nav(view, count, p)),
                )
            })
    }

    fn sidebar_shortcuts(&self, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .pt_4()
            .border_t_1()
            .border_color(rgb(p.rail_line))
            .flex_shrink_0()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(
                Button::new("shortcuts-toggle")
                    .small()
                    .ghost()
                    .w_full()
                    .h(px(32.))
                    .text_color(rgb(p.muted))
                    .accessibility_label(lang.text("shortcuts"))
                    .child(
                        div()
                            .flex_1()
                            .text_left()
                            .text_xs()
                            .child(lang.text("shortcuts")),
                    )
                    .child(glyph(
                        if self.show_shortcuts {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        },
                        12.,
                        p.muted,
                    ))
                    .on_click(self.actions.listener(ViewAction::ToggleShortcuts)),
            )
            .when(self.show_shortcuts, |el| {
                el.children(
                    [
                        ("j / k", lang.text("shortcut-move")),
                        ("x", lang.text("shortcut-complete")),
                        ("w", lang.text("shortcut-work")),
                        ("e", lang.text("shortcut-edit")),
                        ("o", lang.text("open-in-logseq")),
                        ("1–0", lang.text("shortcut-view")),
                        ("c", lang.view(View::Calendar)),
                        ("/", lang.text("shortcut-search")),
                        ("Esc", lang.text("shortcut-clear-filters")),
                        ("t / d", lang.text("shortcut-appearance")),
                    ]
                    .map(|(key, text)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py(px(2.))
                            .child(
                                div().min_w(px(34.)).child(
                                    div()
                                        .px_1()
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(rgb(p.line))
                                        .bg(rgb(p.canvas))
                                        .font_family("monospace")
                                        .text_size(px(10.))
                                        .child(key),
                                ),
                            )
                            .child(text)
                    }),
                )
            })
    }
    fn nav(&self, view: View, count: usize, p: Palette) -> Stateful<Div> {
        let selected = self.view == view;
        let (icon, tone) = match view {
            View::Today => (Some("icons/sunrise.svg"), p.blue),
            View::Overdue => (Some("icons/circle-alert.svg"), p.red),
            View::Upcoming => (Some("icons/calendar.svg"), p.priority_c),
            View::Anytime => (Some("icons/inbox.svg"), p.muted),
            View::Someday => (Some("icons/archive.svg"), p.muted),
            View::Calendar => (Some("icons/calendar.svg"), p.blue),
            View::Status(marker) => (None, p.status(marker)),
        };
        div()
            .id(view.label())
            .h(px(36.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .mb(px(3.))
            .rounded(px(6.))
            .when(selected, |el| {
                el.bg(rgb(p.rail_selected))
                    .text_color(rgb(p.rail_selected_ink))
                    .font_weight(FontWeight::MEDIUM)
            })
            .hover(move |el| {
                el.bg(rgb(if selected {
                    p.rail_selected
                } else {
                    mixed_color(p.rail, p.rail_selected, 0.6)
                }))
            })
            .cursor_pointer()
            .on_click(self.actions.listener(ViewAction::Navigate(view)))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match icon {
                        Some(path) => glyph(path, 16., if selected { p.blue } else { tone })
                            .into_any_element(),
                        None => div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb(tone))
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .when(matches!(view, View::Status(_)), |el| {
                        el.font_family("monospace").text_size(px(12.5))
                    })
                    .child(self.locale.view(view)),
            )
            .when(view != View::Calendar, |el| {
                el.child(
                    div()
                        .min_w(px(22.))
                        .text_center()
                        .rounded(px(5.))
                        .when(selected, |el| el.bg(rgb(p.canvas)))
                        .text_size(px(11.))
                        .text_color(rgb(if selected { p.blue_ink } else { p.muted }))
                        .child(count.to_string()),
                )
            })
    }
}
