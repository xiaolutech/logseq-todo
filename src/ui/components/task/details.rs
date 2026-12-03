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
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::Task;
use logseq_todo::tasks::TaskId;

use super::TaskAction;
use super::marker::StatusCircle;
use super::menu::{priority_menu, status_menu};
use super::outline::{OutlineRow, TaskOutline};
use super::priority::priority_tag;
use super::source::TaskSource;
use crate::locale::Locale;
use crate::ui::day::to_civil;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;

#[derive(Clone)]
pub(in crate::ui) enum TaskDetailsEvent {
    Edit(TaskAction),
    Close,
    OpenSource,
    Select(TaskId),
    EditSubtask(TaskId, TaskAction),
}

/// The full-width task zoom. The caller owns the draft, planning inputs and resolved outline.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskDetails {
    pub task: Task,
    /// The page or journal label for the source breadcrumb.
    pub page: String,
    pub view: String,
    pub outline: Vec<OutlineRow>,
    pub input: Entity<TextareaState>,
    /// SCHEDULED, then DEADLINE.
    pub dates: [Entity<DatePickerState>; 2],
    pub locale: Locale,
    pub today: NaiveDate,
    pub busy: bool,
    pub error: Option<String>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskDetailsEvent>,
}

impl RenderOnce for TaskDetails {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let source = TaskSource {
            view: self.view.clone(),
            page: self.page.clone(),
            ancestors: self.task.ancestors().to_vec(),
            locale: self.locale,
            palette: p,
            on_open: self.on_event.map(|()| TaskDetailsEvent::OpenSource),
        };
        let body = div()
            .w_full()
            .max_w(px(768.))
            .px_6()
            .pb_10()
            .child(div().ml(px(32.)).mb_2().child(source))
            .child(self.text())
            .child(div().ml(px(32.)).child(self.planning()))
            .child(div().ml(px(32.)).mt_3().child(TaskOutline {
                rows: std::mem::take(&mut self.outline),
                busy: self.busy,
                palette: p,
                on_event: self.on_event.clone(),
            }));
        div()
            .id("task-details")
            .debug_selector(|| "task-zoom".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .child(self.header())
            .child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "task-zoom-{}",
                        self.task.id()
                    )))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .justify_center()
                    .child(body),
            )
    }
}

impl TaskDetails {
    fn header(&self) -> Div {
        let lang = self.locale;
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(52.))
            .px_5()
            .flex_shrink_0()
            .child(
                Button::new("close-details")
                    .small()
                    .ghost()
                    .icon(Icon::empty().path("icons/chevron-left.svg"))
                    .label(self.view.clone())
                    .accessibility_label(lang.text("back-to-list"))
                    .tooltip(lang.text("back-to-list"))
                    .on_click(self.on_event.listener(TaskDetailsEvent::Close)),
            )
            .child(
                Button::new("open-in-logseq")
                    .small()
                    .ghost()
                    .label(lang.text("open-in-logseq"))
                    .on_click(self.on_event.listener(TaskDetailsEvent::OpenSource)),
            )
    }

    fn text(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .child(StatusCircle {
                        status: self.task.status,
                        priority: self.task.priority(),
                        before: None,
                        enabled: !self.busy,
                        palette: p,
                        on_change: self.on_event.map(TaskDetailsEvent::Edit),
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Textarea::new(&self.input)
                                .appearance(false)
                                .bordered(false)
                                .aria_label(lang.text("task-text"))
                                .px_0()
                                .py_0()
                                .text_size(px(24.))
                                .line_height(px(32.))
                                .font_weight(FontWeight::BOLD),
                        ),
                    ),
            )
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .ml(px(32.))
                        .text_xs()
                        .text_color(rgb(p.red))
                        .child(error),
                )
            })
            .child(
                div()
                    .ml(px(32.))
                    .text_xs()
                    .text_color(rgb(p.faint))
                    .child(if self.busy {
                        lang.text("saving")
                    } else {
                        lang.text("save-hint")
                    }),
            )
    }

    fn planning(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let on_change = self.on_event.map(TaskDetailsEvent::Edit);
        let status = status_menu(
            self.task.status,
            Button::new("detail-status")
                .small()
                .ghost()
                .label(format!("{}  ▾", self.task.status.as_str()))
                .disabled(self.busy),
            &on_change,
        );
        let priority = priority_menu(
            self.task.priority(),
            Button::new("detail-priority")
                .small()
                .ghost()
                .child(priority_tag(self.task.priority(), p))
                .disabled(self.busy),
            self.locale,
            &on_change,
        );
        let field = |label: String| {
            div().min_w_0().flex().items_center().gap_2().child(
                div()
                    .w(px(64.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(label),
            )
        };
        let dates = self
            .dates
            .iter()
            .zip([lang.text("scheduled"), lang.text("deadline")])
            .map(|(state, label)| {
                field(label).child(div().min_w_0().flex_1().child(self.date_field(state)))
            });
        let total = self.outline.iter().filter(|row| row.task.is_some()).count();
        let completed = self
            .outline
            .iter()
            .filter(|row| {
                row.task
                    .as_ref()
                    .is_some_and(|task| task.status == TaskMarker::Done)
            })
            .count();
        div()
            .mt_3()
            .border_b_1()
            .border_color(rgb(p.line))
            .pb_4()
            .grid()
            .grid_cols(2)
            .gap_x_5()
            .gap_y_2()
            .child(field(lang.text("status")).child(status))
            .child(field(lang.text("priority")).child(priority))
            .children(dates)
            .child(
                field(lang.text("page")).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .child(self.page.clone()),
                ),
            )
            .when(total > 0, |el| {
                el.child(
                    field(lang.text("progress")).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(64.))
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(rgb(p.line))
                                    .child(
                                        div()
                                            .w(relative(completed as f32 / total as f32))
                                            .h_full()
                                            .rounded_full()
                                            .bg(rgb(p.muted)),
                                    ),
                            )
                            .child(format!("{completed}/{total}")),
                    ),
                )
            })
    }

    fn date_field(&self, state: &Entity<DatePickerState>) -> Div {
        let (lang, today) = (self.locale, self.today);
        let next_week = today + Days::new(7 - u64::from(today.weekday().num_days_from_monday()));
        let presets = [
            (lang.text("today"), today),
            (lang.text("tomorrow"), today + Days::new(1)),
            (lang.text("next-week"), next_week),
        ];
        div().min_w_0().child(
            DatePicker::new(state)
                .small()
                .appearance(false)
                .w_full()
                .placeholder(lang.text("no-date"))
                .cleanable(true)
                .disabled(self.busy)
                .presets(
                    presets
                        .into_iter()
                        .map(|(label, day)| DateRangePreset::single(label, to_civil(day)))
                        .collect(),
                ),
        )
    }
}
