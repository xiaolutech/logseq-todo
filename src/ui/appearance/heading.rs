use gpui::{ClipboardItem, Context, Div, FontWeight, div, prelude::*, px, rgb};
use gpui_component::button::{Button, ButtonVariants};
use logseq_todo::tasks::View;

use super::super::TodoApp;
use crate::ui::theme::{Palette, Tokens, mixed_color};
use crate::ui::widgets::{button, glyph};

impl TodoApp {
    pub(super) fn heading(&self, _total: usize, p: Palette, cx: &Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .pt_3()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(self.graph_open(), |el| {
                el.child(div().pb(px(6.)).child(self.search_bar(p, cx)))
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
        // A held draft has a notice of its own below, so a page error is the only banner here.
        let error = self.error.clone();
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
                    && self.error.is_none()
                    && self.watch_failure.is_none(),
                |el| el.child(self.empty_state(p)),
            )
            .when_some(error, |el, error| el.child(self.error_banner(error, p, cx)))
            .when_some(self.watch_failure.clone(), |el, failure| {
                el.child(self.watch_banner(failure, p, cx))
            })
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
            .child(div().min_w_0().flex_1().child(error).when(
                self.graph_open() && !self.busy(),
                |el| {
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
                },
            ))
    }

    /// The held conflict draft, floating over the window instead of sitting in the page: its
    /// buttons belong to the window rather than to a page, so tabbing to one never takes focus
    /// off a Zoom's title and saves the draft on the way.
    pub(super) fn draft_notice(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<Div>> {
        let lang = self.locale;
        let shown = self.held_draft_index()?;
        let draft = self.recovered_drafts.get(shown)?;
        let held = self.recovered_drafts.len();
        let other = (held > 1).then(|| {
            self.recovered_drafts
                .iter()
                .skip(shown + 1)
                .chain(self.recovered_drafts.iter().take(shown))
                .next()
                .map(|draft| draft.task.clone())
        });
        // Only a draft whose graph is open and whose task still resolves can be reopened; then
        // the notice also names what Logseq holds now, so the reader can compare at a glance.
        let reopen = self.draft_can_reopen();
        let current_title = self
            .shown_draft_task_index()
            .map(|index| self.tasks[index].editable_text());
        Some(
            div()
                .id("draft-notice")
                .debug_selector(|| "draft-notice".into())
                .absolute()
                .top(Tokens::TITLEBAR_HEIGHT + px(8.))
                .right(px(16.))
                .w(px(420.))
                .max_w_full()
                .rounded_md()
                .border_1()
                .border_color(rgb(mixed_color(p.canvas, p.red, 0.25)))
                .p_3()
                .flex()
                .items_start()
                .gap_3()
                .text_sm()
                .text_color(rgb(p.red))
                .bg(rgb(p.canvas))
                .shadow_lg()
                .child(glyph("icons/circle-alert.svg", 16., p.red))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            self.error
                                .clone()
                                .unwrap_or_else(|| lang.text("draft-held")),
                        )
                        .when(held > 1, |el| {
                            el.child(div().mt_1().child(lang.variable("draft-held-of", "shown", {
                                format!("{}/{held}", shown + 1)
                            })))
                        })
                        .when_some(current_title, |el, title| {
                            el.child(
                                div()
                                    .debug_selector(|| "draft-current-title".into())
                                    .mt_1()
                                    .child(lang.variable("draft-current-title", "title", title)),
                            )
                        })
                        .when(
                            self.held_draft_of(&draft.task)
                                .zip(self.editor.as_ref())
                                .is_some_and(|(draft, editor)| editor.task == draft.task),
                            |el| {
                                el.child(
                                    div()
                                        .debug_selector(|| "draft-kept-without-saving".into())
                                        .mt_1()
                                        .text_xs()
                                        .child(lang.text("draft-kept-without-saving")),
                                )
                            },
                        )
                        .child(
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
                                                // After a keyboard-activated button the
                                                // window takes the keyboard back, so closing
                                                // the notice never leaves focus on a control
                                                // that is gone.
                                                if event.is_keyboard() {
                                                    app.focus.focus(window, cx);
                                                }
                                            },
                                        )),
                                )
                                .when_some(other.flatten(), |el, next| {
                                    el.child(
                                        button("move-draft-header", lang.text("move-draft"), p)
                                            .tooltip(lang.text("move-draft-hint"))
                                            .on_click(cx.listener(
                                                move |app, event: &gpui::ClickEvent, window, cx| {
                                                    app.draft_shown = Some(next.clone());
                                                    if event.is_keyboard() {
                                                        app.focus.focus(window, cx);
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                }),
                        ),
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

    /// The persistent notice while the file watcher is not running.
    ///
    /// It is separate from `error`: a manual refresh clears a transient error but cannot restore
    /// external syncing, so this stays until the notice's own action installs a watcher.
    pub(super) fn watch_banner(&self, failure: String, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .debug_selector(|| "watch-inactive-notice".into())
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
                    .child(failure)
                    .when(self.opening.is_none(), |el| {
                        el.child(
                            div().mt_2().child(
                                button("watch-reconnect", lang.text("watch-reconnect"), p)
                                    .debug_selector(|| "watch-reconnect".into())
                                    .on_click(cx.listener(
                                        |app, event: &gpui::ClickEvent, window, cx| {
                                            app.reconnect_watcher(cx);
                                            if event.is_keyboard() && app.watch_failure.is_none() {
                                                app.focus.focus(window, cx);
                                            }
                                        },
                                    )),
                            ),
                        )
                    }),
            )
    }
}
