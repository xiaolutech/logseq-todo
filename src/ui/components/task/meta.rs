use chrono::{DateTime, Local, NaiveDate};
use gpui::{App, ElementId, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb, rgba};
use gpui_component::{progress::ProgressCircle, tooltip::Tooltip};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::Planned;

use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;

/// The planning information aligned under a task's title.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    /// The row this metadata belongs to; date chips need it for a unique hover id.
    pub row: usize,
    pub progress: Option<(usize, usize)>,
    pub scheduled: Option<Planned>,
    pub deadline: Option<Planned>,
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
            .gap(Tokens::SPACE_8)
            .text_size(Tokens::TEXT_SMALL)
            .line_height(px(16.))
            .text_color(rgb(p.muted))
            .children(
                [
                    (PlanningKind::Scheduled, self.scheduled),
                    (PlanningKind::Deadline, self.deadline),
                ]
                .into_iter()
                .filter_map(|(kind, planned)| {
                    let planned = planned?;
                    Some(TaskDate {
                        kind,
                        row: self.row,
                        date: planned.day,
                        time: planned.time,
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
                            .gap(Tokens::SPACE_4)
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
    /// The row this chip sits in, so its hover id is unique.
    pub row: usize,
    pub date: NaiveDate,
    /// The start time the planning stamp wrote, if any.
    pub time: Option<(u8, u8)>,
    pub active: bool,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for TaskDate {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let days = (self.date - self.today).num_days();
        // A deadline carries the urgency; "today" is only calm when it is a plan, not a due date.
        // Overdue first, then every deadline three days out or closer — today included — so the
        // colour warms as the deadline approaches instead of dropping back to blue at day zero.
        let (tone, tint, relative) = if self.active && days < 0 {
            (
                p.red,
                Some(rgba(p.red << 8 | 20)),
                Some(self.locale.count("overdue-days", (-days) as usize)),
            )
        } else if self.active && self.kind == PlanningKind::Deadline && days <= 3 {
            (
                p.amber,
                Some(rgba(p.amber << 8 | 20)),
                Some(match days {
                    0 => self.locale.text("today"),
                    1 => self.locale.text("tomorrow"),
                    _ => self.locale.count("days-from-now", days as usize),
                }),
            )
        } else if self.active && days == 0 {
            (
                p.blue,
                Some(rgb(p.blue_tint)),
                Some(self.locale.text("today")),
            )
        } else {
            (p.muted, None, None)
        };
        let prefix = self.locale.text(match self.kind {
            PlanningKind::Scheduled => "scheduled-short",
            PlanningKind::Deadline => "deadline-short",
        });
        let label = relative.unwrap_or_else(|| self.locale.task_date(self.date, self.today));
        // The chip shows the closest label; hovering names the exact day and the clock time the
        // planning stamp carried, which the label has no room for.
        let tooltip = self.locale.planned_date(self.kind, self.date, self.time);
        let kind = match self.kind {
            PlanningKind::Scheduled => "scheduled",
            PlanningKind::Deadline => "deadline",
        };
        let mut chip = div()
            .id(ElementId::Name(
                format!("task-date-{}-{kind}", self.row).into(),
            ))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(Tokens::SPACE_4)
            .text_size(Tokens::TEXT_SMALL)
            .line_height(px(16.))
            .text_color(rgb(tone))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        if let Some(tint) = tint {
            chip = chip
                .bg(tint)
                .px(px(5.))
                .py(px(1.))
                .rounded(Tokens::RADIUS_MD);
        }
        chip.child(match self.kind {
            PlanningKind::Scheduled => glyph("icons/calendar.svg", 10., tone),
            PlanningKind::Deadline => glyph("icons/flag.svg", 10., tone),
        })
        .child(format!("{prefix} {label}"))
    }
}
