use gpui::{ClipboardItem, Context, Div, FontWeight, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::View;

use super::super::TodoApp;
use super::MACOS_TITLEBAR;
use super::theme::{Palette, mixed_color};
use super::widgets::{button, glyph};

impl TodoApp {
    pub(super) fn heading(&self, total: usize, p: Palette, cx: &Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .pt(if MACOS_TITLEBAR { px(20.) } else { px(44.) })
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_size(px(30.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.view(self.view))
                    .child(
                        div()
                            .mt_1()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .bg(rgb(p.blue_tint))
                            .text_color(rgb(p.blue_ink))
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(lang.count("task-count", total)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(if self.view == View::Upcoming {
                        lang.text("upcoming-range")
                    } else {
                        lang.heading_date(self.today)
                    }),
            )
            .when(self.graph_open(), |el| {
                el.child(self.filter_controls(false, p, cx))
            })
    }

    pub(super) fn heading_notices(
        &self,
        total: usize,
        completed: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = self.locale;
        let calendar_with_graph = self.view == View::Calendar && self.graph_open();
        let error = self
            .external_draft
            .as_ref()
            .map(|_| lang.text("error-stale-task"))
            .or_else(|| self.error.clone());
        div()
            .when(!calendar_with_graph, |el| el.pb_5())
            .flex()
            .flex_col()
            .gap_1()
            // The store leaves the app while a command runs on it, so a graph that is open stays
            // open through its edits: only a first read is worth a full block.
            .when(self.busy() && self.graph_open(), |el| {
                el.child(
                    div()
                        .debug_selector(|| "graph-loading".into())
                        .mt_6()
                        .text_sm()
                        .text_color(rgb(p.muted))
                        .child(lang.text("loading")),
                )
            })
            .when(
                self.busy() && !self.graph_open() && !calendar_with_graph,
                |el| el.child(self.opening_graph(p)),
            )
            .when(
                self.graph_open()
                    && self.view != View::Calendar
                    && !self.busy()
                    && total + completed == 0
                    && self.error.is_none(),
                |el| el.child(self.empty_state(p)),
            )
            .when_some(error, |el, error| el.child(self.error_banner(error, p, cx)))
            .when(!self.graph_open() && !self.busy(), |el| {
                el.child(self.no_graph(p, cx))
            })
    }

    pub(super) fn filter_controls(&self, compact: bool, p: Palette, cx: &Context<Self>) -> Div {
        let lang = self.locale;
        let selected = self.filters.tag.as_ref();
        let label = selected.map_or_else(|| lang.text("all-tags"), |tag| format!("#{}", tag.name));
        let this = cx.weak_entity();
        div()
            .when(!compact, |el| {
                el.mt_5().pb_5().border_b_1().border_color(rgb(p.line))
            })
            .flex()
            .items_center()
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.filters.input)
                        .small()
                        .prefix(glyph("icons/search.svg", 14., p.muted))
                        .cleanable(true),
                ),
            )
            .child(
                Button::new("tag-filter")
                    .small()
                    .outline()
                    .max_w(px(160.))
                    .child(div().truncate().child(label))
                    .child("▾")
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(entity) = this.upgrade() else {
                            return menu;
                        };
                        let app = entity.read(cx);
                        let selected = app.filters.tag.as_ref().map(|tag| tag.key.clone());
                        let tags = app.view_tags();
                        std::iter::once(None)
                            .chain(tags.into_iter().map(Some))
                            .fold(menu.scrollable(true), |menu, tag| {
                                let checked = tag.as_ref().map(|tag| &tag.key) == selected.as_ref();
                                let label = tag.as_ref().map_or_else(
                                    || lang.text("all-tags"),
                                    |tag| format!("#{}", tag.name),
                                );
                                let app = this.clone();
                                menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                                    move |_, _, cx| {
                                        app.update(cx, |app, cx| app.set_tag(tag.clone(), cx)).ok();
                                    },
                                ))
                            })
                    }),
            )
            .when(selected.is_some(), |el| {
                let label = lang.text("clear-tag-filter");
                el.child(
                    div().debug_selector(|| "clear-tag-filter".into()).child(
                        Button::new("clear-tag-filter")
                            .small()
                            .outline()
                            .icon(Icon::empty().path("icons/close.svg"))
                            .accessibility_label(label.clone())
                            .tooltip(label)
                            .on_click(cx.listener(|app, _, _, cx| app.set_tag(None, cx))),
                    ),
                )
            })
    }

    fn empty_state(&self, p: Palette) -> Div {
        let lang = self.locale;
        let empty = div()
            .py(px(96.))
            .flex()
            .flex_col()
            .items_center()
            .text_center();
        if self.filters.is_active() {
            return empty
                .text_color(rgb(p.muted))
                .child(lang.text("no-filter-matches"));
        }
        empty
            .when(self.view == View::Today, |empty| {
                empty
                    .child(
                        div()
                            .size(px(64.))
                            .rounded_full()
                            .bg(rgb(p.blue_tint))
                            .flex()
                            .items_center()
                            .justify_center()
                            .mb_5()
                            .child(glyph("icons/sun.svg", 28., p.blue)),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::MEDIUM)
                            .child(lang.text("empty-today")),
                    )
                    .child(
                        div()
                            .mt(px(6.))
                            .max_w(px(320.))
                            .text_color(rgb(p.muted))
                            .child(lang.text("empty-today-hint")),
                    )
            })
            .when(self.view != View::Today, |empty| {
                empty.text_color(rgb(p.muted)).child(lang.text("no-tasks"))
            })
    }

    fn error_banner(&self, error: String, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .mt_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(mixed_color(p.canvas, p.red, 0.25)))
            .p_3()
            .flex()
            .items_start()
            .gap_3()
            .text_sm()
            .text_color(rgb(p.red))
            .bg(rgb(mixed_color(p.canvas, p.red, 0.1)))
            .child(glyph("icons/circle-alert.svg", 16., p.red))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(error)
                    .when(self.external_draft.is_some(), |el| {
                        el.child(div().mt_2().child(
                            button("copy-draft", lang.text("copy-draft"), p).on_click(cx.listener(
                                |app, _, _, cx| {
                                    if let Some(draft) = app.external_draft.take() {
                                        cx.write_to_clipboard(ClipboardItem::new_string(draft));
                                        cx.notify();
                                    }
                                },
                            )),
                        ))
                    })
                    .when(
                        self.external_draft.is_none() && self.graph_open() && !self.busy(),
                        |el| {
                            el.child(div().mt_2().child(
                                button("error-refresh", lang.text("refresh"), p).on_click(
                                    cx.listener(|app, _, _, cx| app.update_graph(None, cx)),
                                ),
                            ))
                        },
                    ),
            )
    }

    /// The first read of a graph the app has not opened before: the page is already the app's,
    /// and the rows arrive when the background pass finishes. An edit on a graph that is already
    /// open is not this: it keeps its rows and shows the loading line instead.
    fn opening_graph(&self, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .debug_selector(|| "opening-graph".into())
            .py(px(80.))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .gap_2()
            .child(glyph("icons/folder-open.svg", 40., p.muted))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::MEDIUM)
                    .child(lang.text("opening-graph-title")),
            )
            .when_some(self.opening.clone(), |el, path| {
                el.child(
                    div()
                        .max_w(px(520.))
                        .text_sm()
                        .text_color(rgb(p.muted))
                        .child(path.display().to_string()),
                )
            })
            .child(
                div()
                    .max_w(px(360.))
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(lang.text("opening-graph-hint")),
            )
    }

    fn no_graph(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .debug_selector(|| "no-graph".into())
            .py(px(80.))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .gap_2()
            .child(glyph("icons/folder-open.svg", 40., p.muted))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::MEDIUM)
                    .child(lang.text("no-graph-title")),
            )
            .child(
                div()
                    .max_w(px(320.))
                    .text_color(rgb(p.muted))
                    .child(lang.text("open-graph-hint")),
            )
            .child(
                div().mt_4().child(
                    Button::new("open-empty")
                        .primary()
                        .label(lang.text("open-graph-action"))
                        .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                ),
            )
    }
}
