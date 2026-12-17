use gpui::{ClipboardItem, Context, Div, FontWeight, div, prelude::*, px, rgb};
use gpui_component::button::{Button, ButtonVariants};
use logseq_todo::tasks::View;

use super::super::TodoApp;
use crate::ui::theme::{Palette, Tokens, mixed_color};
use crate::ui::widgets::{button, glyph};

impl TodoApp {
    pub(super) fn heading(&self, _total: usize, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .pt_3()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(self.graph_open(), |el| {
                el.child(div().pb(px(6.)).child(self.search_bar(p)))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_size(Tokens::TEXT_VIEW_HEADING)
                    .font_weight(FontWeight::BOLD)
                    .child(lang.view(self.view)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .text_color(rgb(p.muted))
                    .child(if self.view == View::Upcoming {
                        lang.variable(
                            "upcoming-range",
                            "days",
                            self.horizon().upcoming().to_string(),
                        )
                    } else {
                        lang.heading_date(self.today)
                    }),
            )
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
        let error = self.error.clone().or_else(|| {
            self.external_draft
                .as_ref()
                .map(|_| lang.text("error-stale-task"))
        });
        div()
            .when(!calendar_with_graph, |el| el.pb_5())
            .flex()
            .flex_col()
            .gap_1()
            // A graph that is already open keeps its rows through every edit, so work in flight
            // needs no loading line: one would only push the list down and back as it appears and
            // disappears. Controls stay disabled via `busy()` while a command runs. Only a first
            // read is worth a full block.
            .when(
                self.busy() && !self.graph_open() && !calendar_with_graph,
                |el| el.child(self.opening_graph(p)),
            )
            .when(!self.skipped_pages.is_empty(), |el| {
                let files = self
                    .skipped_pages
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                el.child(
                    div()
                        .debug_selector(|| "skipped-pages-notice".into())
                        .mt_2()
                        .rounded_md()
                        .p_3()
                        .text_sm()
                        .text_color(rgb(p.muted))
                        .bg(rgb(p.panel))
                        .child(lang.variable("skipped-pages", "files", files)),
                )
            })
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
                            .mt(Tokens::SPACE_6)
                            .max_w(Tokens::NARROW_COLUMN_WIDTH)
                            .text_color(rgb(p.muted))
                            .child(lang.text("empty-today-hint")),
                    )
            })
            .when(self.view != View::Today, |empty| {
                empty.text_color(rgb(p.muted)).child(lang.text("no-tasks"))
            })
    }

    pub(super) fn error_banner(&self, error: String, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let draft = self.external_draft.is_some();
        // Only a draft whose graph is open and whose task still resolves can be reopened; the
        // banner then also names what Logseq holds now, so the reader can compare at a glance.
        let reopen = self.draft_can_reopen();
        let current_title = self
            .draft_task_index()
            .map(|index| self.tasks[index].editable_text());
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
                    .when_some(current_title, |el, title| {
                        el.child(
                            div()
                                .debug_selector(|| "draft-current-title".into())
                                .mt_1()
                                .child(lang.variable("draft-current-title", "title", title)),
                        )
                    })
                    .when(draft, |el| {
                        el.child(
                            div()
                                .mt_2()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .when(reopen, |el| {
                                    el.child(
                                        button("open-draft-task", lang.text("open-draft-task"), p)
                                            .on_click(cx.listener(
                                                |app, event: &gpui::ClickEvent, window, cx| {
                                                    app.reopen_draft_task(window, cx);
                                                    if event.is_keyboard() {
                                                        app.focus.focus(window, cx);
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                })
                                .child(button("copy-draft", lang.text("copy-draft"), p).on_click(
                                    cx.listener(|app, event: &gpui::ClickEvent, window, cx| {
                                        if let Some(text) = app.draft_copy_text(cx) {
                                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                                            if event.is_keyboard() {
                                                app.focus.focus(window, cx);
                                            }
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .child(
                                    button("dismiss-draft", lang.text("dismiss-draft"), p)
                                        .on_click(cx.listener(
                                            |app, event: &gpui::ClickEvent, window, cx| {
                                                app.dismiss_draft(window, cx);
                                                if event.is_keyboard() {
                                                    app.focus.focus(window, cx);
                                                }
                                            },
                                        )),
                                ),
                        )
                    })
                    .when(!draft && self.graph_open() && !self.busy(), |el| {
                        el.child(div().mt_2().child(
                            button("error-refresh", lang.text("refresh"), p).on_click(cx.listener(
                                |app, event: &gpui::ClickEvent, window, cx| {
                                    app.update_graph(None, cx);
                                    if event.is_keyboard() && app.error.is_none() {
                                        app.focus.focus(window, cx);
                                    }
                                },
                            )),
                        ))
                    }),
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
                    .max_w(Tokens::NARROW_COLUMN_WIDTH)
                    .text_color(rgb(p.muted))
                    .child(lang.text("open-graph-hint")),
            )
            .child(
                div().mt_4().child(
                    Button::new("open-empty")
                        .primary()
                        .label(lang.text("open-graph-action"))
                        .on_click(cx.listener(|app, _, window, cx| app.choose_graph(window, cx))),
                ),
            )
    }
}
