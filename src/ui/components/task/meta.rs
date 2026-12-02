use chrono::{DateTime, Local, NaiveDate};
use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::deadline_soon;

use crate::locale::Locale;
use crate::ui::appearance::theme::{Palette, mixed_color};
use crate::ui::appearance::widgets::glyph;

/// The line under a task title: its page, SCHEDULED/DEADLINE chips, parent-block breadcrumb and,
/// in activity views, when it last changed.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    pub page: Option<String>,
    pub scheduled: Option<NaiveDate>,
    pub deadline: Option<NaiveDate>,
    pub active: bool,
    pub highlight_due_soon: bool,
    pub ancestors: Vec<String>,
    pub activity_time: Option<i64>,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
}

impl TaskMeta {
    fn chip(&self, kind: PlanningKind, date: NaiveDate) -> Option<PlanningChip> {
        let due_soon = self.highlight_due_soon
            && self.active
            && kind == PlanningKind::Deadline
            && deadline_soon(date, self.today);
        if kind == PlanningKind::Deadline && !due_soon && self.scheduled == Some(date) {
            return None;
        }
        let tone = if due_soon {
            PlanningTone::DueSoon
        } else if self.active && date == self.today {
            PlanningTone::Today
        } else if self.active && date < self.today {
            PlanningTone::Overdue
        } else {
            PlanningTone::Plain
        };
        Some(PlanningChip {
            kind,
            label: self.locale.task_date(date, self.today),
            tone,
            palette: self.palette,
        })
    }
}

impl RenderOnce for TaskMeta {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lang = self.locale;
        let ancestors = self
            .ancestors
            .iter()
            .map(|title| {
                if title.is_empty() {
                    lang.text("untitled-block")
                } else {
                    title.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" › ");
        let activity_time = self
            .activity_time
            .and_then(DateTime::from_timestamp_micros)
            .map(|time| {
                let local = time.with_timezone(&Local);
                format!(
                    "{} · {}",
                    lang.task_date(local.date_naive(), self.today),
                    local.format("%H:%M")
                )
            });
        let chips: Vec<_> = [
            (PlanningKind::Scheduled, self.scheduled),
            (PlanningKind::Deadline, self.deadline),
        ]
        .into_iter()
        .filter_map(|(kind, date)| self.chip(kind, date?))
        .collect();
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(rgb(self.palette.faint))
            .when_some(self.page, |el, page| {
                el.child(div().min_w_0().max_w_full().truncate().child(page))
            })
            .children(chips)
            .when(!ancestors.is_empty(), |el| {
                el.child(div().min_w_0().max_w_full().truncate().child(ancestors))
            })
            .when_some(activity_time, |el, time| {
                el.child(div().max_w_full().truncate().child(time))
            })
    }
}

#[derive(Clone, Copy)]
enum PlanningTone {
    DueSoon,
    Today,
    Overdue,
    Plain,
}

/// A SCHEDULED or DEADLINE date, tinted by how urgent it is.
#[derive(IntoElement)]
struct PlanningChip {
    kind: PlanningKind,
    label: String,
    tone: PlanningTone,
    palette: Palette,
}

impl RenderOnce for PlanningChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let colors = match self.tone {
            PlanningTone::DueSoon => Some((p.warning_ink, mixed_color(p.canvas, p.amber, 0.16))),
            PlanningTone::Today => Some((p.blue_ink, p.blue_tint)),
            PlanningTone::Overdue => Some((p.red, mixed_color(p.canvas, p.red, 0.1))),
            PlanningTone::Plain => None,
        };
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(6.))
            .px(px(6.))
            .py(px(2.))
            .when_some(colors, |el, (ink, bg)| el.bg(rgb(bg)).text_color(rgb(ink)))
            .child(glyph(
                if self.kind == PlanningKind::Scheduled {
                    "icons/calendar.svg"
                } else {
                    "icons/calendar-clock.svg"
                },
                12.,
                colors.map_or(p.muted, |(ink, _)| ink),
            ))
            .child(self.label)
    }
}
