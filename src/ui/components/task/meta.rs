use chrono::{DateTime, Local, NaiveDate};
use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::progress::ProgressCircle;
use logseq_graph::domain::PlanningKind;

use crate::locale::Locale;
use crate::ui::theme::Palette;

/// The compact source and planning information aligned with a task's title.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    pub progress: Option<(usize, usize)>,
    pub page: Option<String>,
    pub scheduled: Option<NaiveDate>,
    pub deadline: Option<NaiveDate>,
    pub active: bool,
    pub activity_time: Option<i64>,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for TaskMeta {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let activity_time = self
            .activity_time
            .and_then(DateTime::from_timestamp_micros)
            .map(|time| {
                let local = time.with_timezone(&Local);
                format!(
                    "{} · {}",
                    self.locale.task_date(local.date_naive(), self.today),
                    local.format("%H:%M")
                )
            });
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(2.))
            .text_size(px(12.))
            .line_height(px(22.))
            .text_color(rgb(p.muted))
            .when_some(self.page, |el, page| {
                el.child(div().max_w(px(200.)).truncate().child(page))
            })
            .when_some(
                self.progress.filter(|(_, total)| *total > 0),
                |el, (done, total)| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                ProgressCircle::new("child-progress")
                                    .size(px(12.))
                                    .color(rgb(p.muted))
                                    .value(done as f32 / total as f32 * 100.),
                            )
                            .child(format!("{done}/{total}")),
                    )
                },
            )
            .children(
                [
                    (PlanningKind::Scheduled, self.scheduled),
                    (PlanningKind::Deadline, self.deadline),
                ]
                .into_iter()
                .filter_map(|(kind, date)| {
                    Some(TaskDate {
                        kind,
                        date: date?,
                        active: self.active,
                        today: self.today,
                        locale: self.locale,
                        palette: p,
                    })
                }),
            )
            .when_some(activity_time, |el, time| el.child(time))
    }
}

/// A localized planning date; urgency is shared by task rows and task details.
#[derive(IntoElement)]
pub(super) struct TaskDate {
    pub kind: PlanningKind,
    pub date: NaiveDate,
    pub active: bool,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for TaskDate {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let urgent = self.active
            && (self.date < self.today
                || (self.kind == PlanningKind::Deadline && self.date == self.today));
        let label = self.locale.text(match self.kind {
            PlanningKind::Scheduled => "scheduled-label",
            PlanningKind::Deadline => "deadline-label",
        });
        div()
            .flex_shrink_0()
            .text_size(px(12.))
            .text_color(rgb(if urgent {
                self.palette.red
            } else {
                self.palette.muted
            }))
            .child(format!(
                "{label} {}",
                self.locale.task_date(self.date, self.today)
            ))
    }
}
