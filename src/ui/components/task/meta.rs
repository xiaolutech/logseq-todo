use chrono::{DateTime, Local, NaiveDate};
use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb, rgba};
use gpui_component::progress::ProgressCircle;
use logseq_graph::domain::PlanningKind;

use crate::locale::Locale;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

/// The ancestors and planning information aligned under a task's title.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    pub progress: Option<(usize, usize)>,
    pub ancestors: Vec<String>,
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
            .gap(px(8.))
            .pl(px(48.))
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(rgb(p.muted))
            .when(!self.ancestors.is_empty(), |el| {
                el.child(
                    div()
                        .max_w(px(160.))
                        .truncate()
                        .text_color(rgb(p.faint))
                        .child(self.ancestors.join(" › ")),
                )
            })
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
            .when_some(activity_time, |el, time| el.child(time))
    }
}

/// A localized planning chip. Urgency is shared by task rows and task details.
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
        let p = self.palette;
        let days = (self.date - self.today).num_days();
        let (tone, tint, relative) = if self.active && days < 0 {
            (
                p.red,
                Some(rgba(p.red << 8 | 20)),
                Some(self.locale.count("overdue-days", (-days) as usize)),
            )
        } else if self.active && days == 0 {
            (
                p.blue,
                Some(rgb(p.blue_tint)),
                Some(self.locale.text("today")),
            )
        } else if self.active && self.kind == PlanningKind::Deadline && days <= 3 {
            (
                p.amber,
                Some(rgba(p.amber << 8 | 20)),
                Some(if days == 1 {
                    self.locale.text("tomorrow")
                } else {
                    self.locale.count("days-from-now", days as usize)
                }),
            )
        } else {
            (p.muted, None, None)
        };
        let prefix = self.locale.text(match self.kind {
            PlanningKind::Scheduled => "scheduled-short",
            PlanningKind::Deadline => "deadline-short",
        });
        let label = relative.unwrap_or_else(|| self.locale.task_date(self.date, self.today));
        let mut chip = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(rgb(tone));
        if let Some(tint) = tint {
            chip = chip.bg(tint).px(px(5.)).py(px(1.)).rounded(px(5.));
        }
        chip.child(match self.kind {
            PlanningKind::Scheduled => glyph("icons/calendar.svg", 10., tone),
            PlanningKind::Deadline => glyph("icons/flag.svg", 10., tone),
        })
        .child(format!("{prefix} {label}"))
    }
}
