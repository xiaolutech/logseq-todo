use std::path::Path;

use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
};
use logseq_todo::tasks::View;

use super::super::TodoApp;
use super::MACOS_TITLEBAR;
use super::theme::Palette;
use super::widgets::glyph;

impl TodoApp {
    pub(super) fn sidebar_frame(p: Palette) -> Div {
        div()
            .w(px(220.))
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
            .py_6()
            .when(MACOS_TITLEBAR, |el| el.pt_2())
            .child(self.sidebar_brand(p, cx))
            .child(self.sidebar_graph(p, cx))
            .child(self.sidebar_views(p, cx))
            .child(self.sidebar_shortcuts(p, cx))
    }

    fn sidebar_brand(&self, p: Palette, cx: &Context<Self>) -> Div {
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
        let name = self
            .opening
            .as_ref()
            .or(self.root.as_ref())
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
                        .into_iter()
                        .map(|(view, count)| self.nav(view, count, p, cx)),
                )
            })
    }

    fn sidebar_shortcuts(&self, p: Palette, cx: &mut Context<Self>) -> Div {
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
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.show_shortcuts = !app.show_shortcuts;
                        cx.notify();
                    })),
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
}
