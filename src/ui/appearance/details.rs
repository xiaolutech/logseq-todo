use chrono::{Datelike, Days, NaiveDate};
use gpui::{
    App, Div, Entity, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, relative,
    rgb,
};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DatePickerState, DateRangePreset},
    input::{Textarea, TextareaState},
};
use logseq_graph::document::{extract_page_refs, extract_tags};
use logseq_todo::tasks::Task;

use super::actions::{ViewAction, ViewActions};
use super::theme::Palette;
use super::widgets::{button, glyph};
use super::{page_label, task_controls};
use crate::locale::Locale;

#[derive(IntoElement)]
pub(super) struct TaskDetailsView {
    pub task: Task,
    pub input: Entity<TextareaState>,
    pub dates: [Entity<DatePickerState>; 2],
    pub locale: Locale,
    pub today: NaiveDate,
    pub busy: bool,
    pub error: Option<String>,
    pub palette: Palette,
    pub actions: ViewActions,
}

impl RenderOnce for TaskDetailsView {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.render_view()
    }
}

impl TaskDetailsView {
    fn render_view(&self) -> gpui::Stateful<Div> {
        let p = self.palette;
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
            .child(self.details_header(p))
            .child(self.details_text(p))
            .child(self.details_schedule(p))
            .child(self.details_source(&self.task, p))
    }

    fn details_header(&self, p: Palette) -> Div {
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
                    .on_click(self.actions.listener(ViewAction::CloseDetails)),
            )
    }

    fn details_text(&self, p: Palette) -> Div {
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
                Textarea::new(&self.input)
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
                    .child(if self.busy {
                        lang.text("saving")
                    } else {
                        lang.text("save-hint")
                    }),
            )
    }

    fn details_schedule(&self, p: Palette) -> Div {
        let lang = self.locale;
        let priority_menu = task_controls::priority_menu(
            &self.task,
            Button::new("detail-priority")
                .small()
                .outline()
                .label(self.task.priority().map_or_else(
                    || format!("{}  ▾", lang.text("no-priority")),
                    |priority| format!("⚑ {}  ▾", priority.as_str()),
                ))
                .disabled(self.busy),
            self.locale,
            &self.actions,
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
                    .child(
                        option(lang.text("status")).child(task_controls::status_menu(
                            &self.task,
                            Button::new("detail-status")
                                .small()
                                .outline()
                                .label(format!("{}  ▾", self.task.status.as_str()))
                                .disabled(self.busy),
                            &self.actions,
                        )),
                    )
                    .child(option(lang.text("priority")).child(priority_menu)),
            )
            .children(
                self.dates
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
                                    .disabled(self.busy)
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

    fn details_source(&self, task: &Task, p: Palette) -> Div {
        let lang = self.locale;
        let breadcrumb = std::iter::once(page_label(task, self.locale))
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
                    .on_click(
                        self.actions
                            .listener(ViewAction::OpenSource(task.id().clone())),
                    ),
            )
    }
}
