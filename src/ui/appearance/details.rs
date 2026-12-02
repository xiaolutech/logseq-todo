use chrono::{Datelike, Days};
use gpui::{Context, Div, FontWeight, div, prelude::*, px, relative, rgb};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DateRangePreset},
    input::Textarea,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::document::{extract_page_refs, extract_tags};
use logseq_graph::domain::Priority;
use logseq_todo::tasks::{Change, Task, status_group};

use super::super::{Editor, STATUS_ORDER, TodoApp};
use super::theme::Palette;
use super::widgets::{button, glyph};

impl TodoApp {
    pub(super) fn details(
        &self,
        editor: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(index) = self.task_index(&editor.task) else {
            return div().id("task-details-missing");
        };
        div()
            .id("task-details")
            .w(relative(0.40))
            .max_w(px(348.))
            .h_full()
            .overflow_y_scroll()
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .p_6()
            .flex()
            .flex_col()
            .gap_6()
            .child(self.details_header(p, cx))
            .child(self.details_text(editor, p))
            .child(self.details_schedule(editor, p, cx))
            .child(self.details_source(&self.tasks[index], p, cx))
    }

    fn details_header(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(rgb(p.line))
            .pb_3()
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.ink))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.text("task-details")),
            )
            .child(
                Button::new("close-details")
                    .small()
                    .ghost()
                    .icon(Icon::empty().path("icons/close.svg"))
                    .accessibility_label(lang.text("close-details"))
                    .tooltip(lang.text("close-details"))
                    .on_click(cx.listener(|app, _, window, cx| app.close_editor(window, cx))),
            )
    }

    fn details_text(&self, editor: &Editor, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(lang.text("task-text")),
            )
            .child(
                Textarea::new(&editor.input)
                    .appearance(false)
                    .h(px(112.))
                    .p_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.canvas))
                    .text_size(px(16.)),
            )
            .when_some(self.error.clone(), |el, error| {
                el.child(div().text_xs().text_color(rgb(p.red)).child(error))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.faint))
                    .child(if self.busy() {
                        lang.text("saving")
                    } else {
                        lang.text("save-hint")
                    }),
            )
    }

    fn details_schedule(&self, editor: &Editor, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let Some(idx) = self.task_index(&editor.task) else {
            return div();
        };
        let priority_menu = self.priority_menu(
            idx,
            Button::new("detail-priority")
                .small()
                .outline()
                .label(self.tasks[idx].priority().map_or_else(
                    || format!("{}  ▾", lang.text("no-priority")),
                    |priority| format!("⚑ {}  ▾", priority.as_str()),
                ))
                .disabled(self.busy()),
            cx,
        );
        let next_week =
            self.today + Days::new(7 - u64::from(self.today.weekday().num_days_from_monday()));
        let presets = [
            (lang.text("today"), self.today),
            (lang.text("tomorrow"), self.today + Days::new(1)),
            (lang.text("next-week"), next_week),
        ];
        let option = |label: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xs().text_color(rgb(p.muted)).child(label))
        };
        div()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_5()
                    .child(option(lang.text("status")).child(self.status_menu(
                        idx,
                        "detail-status",
                        cx,
                    )))
                    .child(option(lang.text("priority")).child(priority_menu)),
            )
            .children(
                editor
                    .dates
                    .iter()
                    .zip([
                        (lang.text("scheduled"), "icons/calendar.svg"),
                        (lang.text("deadline"), "icons/calendar-clock.svg"),
                    ])
                    .map(|(state, (label, icon))| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(p.muted))
                                    .child(glyph(icon, 14., p.muted))
                                    .child(label),
                            )
                            .child(
                                DatePicker::new(state)
                                    .w_full()
                                    .placeholder(lang.text("no-date"))
                                    .cleanable(true)
                                    .disabled(self.busy())
                                    .presets(
                                        presets
                                            .iter()
                                            .map(|(label, day)| {
                                                DateRangePreset::single(label.clone(), *day)
                                            })
                                            .collect(),
                                    ),
                            )
                    }),
            )
    }

    fn details_source(&self, task: &Task, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let breadcrumb = std::iter::once(self.page_label(task))
            .chain(task.ancestors().iter().cloned())
            .collect::<Vec<_>>()
            .join(" › ");
        let tags = extract_tags(task.title_text())
            .into_iter()
            .map(|tag| format!("#{tag}"));
        let refs = extract_page_refs(task.title_text())
            .into_iter()
            .map(|target| format!("[[{target}]]"));
        let mentions = tags.chain(refs).collect::<Vec<_>>().join("  ");
        div()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(glyph("icons/file-text.svg", 14., p.muted))
                    .child(lang.text("source")),
            )
            .child(div().text_sm().text_color(rgb(p.link)).child(breadcrumb))
            .child(lang.count("block-number", task.block_position() as usize))
            .when(!mentions.is_empty(), |el| {
                el.child(div().text_color(rgb(p.blue)).child(mentions))
            })
            .child(
                button("open-in-logseq", lang.text("open-in-logseq"), p)
                    .mt_2()
                    .self_start()
                    .on_click(cx.listener(|app, _, _, cx| {
                        if let Some(editor) = app.editor.as_ref() {
                            app.jump_to_source(editor.task.clone(), cx);
                        }
                    })),
            )
    }

    fn status_menu(&self, index: usize, id: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let status = self.tasks[index].status;
        let target = (self.graph_generation, self.tasks[index].id().clone());
        let this = cx.weak_entity();
        let busy = self.busy();
        Button::new(id)
            .small()
            .outline()
            .label(format!("{}  ▾", status.as_str()))
            .disabled(busy)
            .dropdown_menu(move |menu, _, _| {
                STATUS_ORDER.into_iter().fold(menu, |menu, marker| {
                    let this = this.clone();
                    menu.item(Self::task_menu_item(
                        marker.as_str().to_owned(),
                        status_group(status) == marker,
                        this,
                        target.clone(),
                        move || Change::Status(marker),
                    ))
                })
            })
    }

    pub(super) fn priority_menu(
        &self,
        index: usize,
        trigger: Button,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let priority = self.tasks[index].priority();
        let target = (self.graph_generation, self.tasks[index].id().clone());
        let this = cx.weak_entity();
        let none = self.locale.text("no-priority");
        trigger.dropdown_menu(move |menu, _, _| {
            [
                None,
                Some(Priority::A),
                Some(Priority::B),
                Some(Priority::C),
            ]
            .into_iter()
            .fold(menu, |menu, choice| {
                let this = this.clone();
                menu.item(Self::task_menu_item(
                    choice.map_or_else(
                        || none.to_owned(),
                        |priority| format!("⚑ {}", priority.as_str()),
                    ),
                    choice == priority,
                    this,
                    target.clone(),
                    move || Change::Priority(choice),
                ))
            })
        })
    }

    pub(in crate::ui) fn task_menu_item(
        label: String,
        checked: bool,
        this: gpui::WeakEntity<Self>,
        (generation, id): (u64, logseq_todo::tasks::TaskId),
        change: impl Fn() -> Change + 'static,
    ) -> PopupMenuItem {
        PopupMenuItem::new(label)
            .checked(checked)
            .on_click(move |_, _, cx| {
                this.update(cx, |app, cx| {
                    if generation == app.graph_generation {
                        app.queue_edit(id.clone(), change(), cx);
                    }
                })
                .ok();
            })
    }
}
