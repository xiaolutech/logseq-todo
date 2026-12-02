use std::path::Path;

use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, rgb};
use logseq_todo::tasks::View;

use super::super::TodoApp;
use super::MACOS_TITLEBAR;
use super::theme::Palette;
use super::widgets::glyph;

impl TodoApp {
    pub(super) fn sidebar_frame(p: Palette) -> Div {
        div()
            .w(px(224.))
            .flex_shrink_0()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.rail_line))
    }

    pub(super) fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        Self::sidebar_frame(p)
            .h_full()
            .flex()
            .flex_col()
            .text_color(rgb(p.rail_ink))
            .px_3()
            .py_5()
            .when(MACOS_TITLEBAR, |el| el.pt_2())
            .child(self.sidebar_brand(p, cx))
            .child(self.sidebar_graph(p, cx))
            .child(self.sidebar_views(p, cx))
            .child(self.sidebar_shortcuts(p))
    }

    fn sidebar_brand(&self, p: Palette, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .min_h(px(36.))
            .gap_2()
            .px(px(10.))
            .child(
                div()
                    .size(px(24.))
                    .rounded(px(6.))
                    .bg(rgb(p.blue))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph("icons/check.svg", 14., p.button_ink)),
            )
            .child(
                div().flex_1().min_w_0().child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.locale.text("app-name")),
                ),
            )
            .child(self.settings(cx))
    }

    fn sidebar_graph(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let lang = self.locale;
        let path = self.opening.as_ref().or(self.root.as_ref()).map_or_else(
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
        div()
            .id("open-graph")
            .mx(px(10.))
            .mt_2()
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(11.))
            .text_color(rgb(p.muted))
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(path.clone()))
            .child("▾")
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(path.clone()).build(window, cx)
            })
            .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx)))
    }

    fn sidebar_views(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let lang = self.locale;
        let statuses = self.status_views();
        div()
            .id("sidebar-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mt_6()
            .children(View::PLANNING.map(|view| self.nav(view, self.view_count(view), p, cx)))
            .child(self.nav(View::Calendar, 0, p, cx))
            .when(!statuses.is_empty(), |el| {
                el.child(
                    div()
                        .mt_7()
                        .mb(px(6.))
                        .px(px(10.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.faint))
                        .child(lang.text("by-status")),
                )
                .children(
                    statuses
                        .into_iter()
                        .map(|(view, count)| self.nav(view, count, p, cx)),
                )
            })
    }

    fn sidebar_shortcuts(&self, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .px(px(10.))
            .pt_2()
            .flex_shrink_0()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(div().mb_1().child(lang.text("shortcuts")))
            .children(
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
    }
}
