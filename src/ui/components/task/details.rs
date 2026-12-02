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
use logseq_todo::tasks::Task;

use super::TaskAction;
use super::menu::{priority_menu, status_menu};
use super::source::TaskSource;
use crate::locale::Locale;
use crate::ui::day::to_civil;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

#[derive(Clone, Copy)]
pub(in crate::ui) enum TaskDetailsEvent {
    Edit(TaskAction),
    Close,
    OpenSource,
}

/// The right-side pane that edits one task: its text, status, priority and planning dates, with
/// where it lives in the graph. The text and date inputs are owned by the caller's editor.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskDetails {
    pub task: Task,
    /// The page or journal label for the source breadcrumb.
    pub page: String,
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let source = TaskSource {
            page: self.page.clone(),
            ancestors: self.task.ancestors().to_vec(),
            block_position: self.task.block_position(),
            title: self.task.title_text().to_owned(),
            locale: self.locale,
            palette: p,
            on_open: self.on_event.map(|()| TaskDetailsEvent::OpenSource),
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
            .child(self.header())
            .child(self.text())
            .child(self.planning())
            .child(source)
    }
}

impl TaskDetails {
    fn header(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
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
                    .on_click(self.on_event.listener(TaskDetailsEvent::Close)),
            )
    }

    fn text(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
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

    fn planning(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let on_change = self.on_event.map(TaskDetailsEvent::Edit);
        let status = status_menu(
            self.task.status,
            Button::new("detail-status")
                .small()
                .outline()
                .label(format!("{}  ▾", self.task.status.as_str()))
                .disabled(self.busy),
            &on_change,
        );
        let priority = priority_menu(
            self.task.priority(),
            Button::new("detail-priority")
                .small()
                .outline()
                .label(self.task.priority().map_or_else(
                    || format!("{}  ▾", lang.text("no-priority")),
                    |priority| format!("⚑ {}  ▾", priority.as_str()),
                ))
                .disabled(self.busy),
            self.locale,
            &on_change,
        );
        let field = |label: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xs().text_color(rgb(p.muted)).child(label))
        };
        let dates = self
            .dates
            .iter()
            .zip([
                (lang.text("scheduled"), "icons/calendar.svg"),
                (lang.text("deadline"), "icons/calendar-clock.svg"),
            ])
            .map(|(state, (label, icon))| self.date_field(state, label, icon));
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
                    .child(field(lang.text("status")).child(status))
                    .child(field(lang.text("priority")).child(priority)),
            )
            .children(dates)
    }

    fn date_field(
        &self,
        state: &Entity<DatePickerState>,
        label: String,
        icon: &'static str,
    ) -> Div {
        let (lang, p, today) = (self.locale, self.palette, self.today);
        let next_week = today + Days::new(7 - u64::from(today.weekday().num_days_from_monday()));
        let presets = [
            (lang.text("today"), today),
            (lang.text("tomorrow"), today + Days::new(1)),
            (lang.text("next-week"), next_week),
        ];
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
                            .into_iter()
                            .map(|(label, day)| DateRangePreset::single(label, to_civil(day)))
                            .collect(),
                    ),
            )
    }
}
