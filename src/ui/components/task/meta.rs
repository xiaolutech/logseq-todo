use chrono::{DateTime, Local, NaiveDate};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb, rgba,
};
use logseq_graph::domain::PlanningKind;

use crate::locale::Locale;
use crate::ui::theme::{Palette, mixed_color};
use crate::ui::widgets::glyph;

/// The line under a task title: its page, labelled SCHEDULED/DEADLINE capsules, the source block
/// number, the parent-block breadcrumb and, in activity views, when it last changed.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    pub page: Option<String>,
    pub scheduled: Option<NaiveDate>,
    pub deadline: Option<NaiveDate>,
    pub active: bool,
    pub ancestors: Vec<String>,
    pub block: u64,
    pub activity_time: Option<i64>,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
}

impl TaskMeta {
    fn chip(&self, kind: PlanningKind, date: NaiveDate) -> DateChip {
        // A deadline that is already today is urgent the same way an overdue one is.
        let overdue = self.active
            && (date < self.today || (kind == PlanningKind::Deadline && date == self.today));
        let tone = match (kind, overdue) {
            (_, true) => DateTone::Overdue,
            (PlanningKind::Scheduled, false) => DateTone::Planned,
            (PlanningKind::Deadline, false) => DateTone::Due,
        };
        DateChip {
            kind,
            date,
            tone,
            today: self.today,
            locale: self.locale,
            palette: self.palette,
        }
    }
}

impl RenderOnce for TaskMeta {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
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
        let dates = [
            (PlanningKind::Scheduled, self.scheduled),
            (PlanningKind::Deadline, self.deadline),
        ]
        .into_iter()
        .filter_map(|(kind, date)| Some(self.chip(kind, date?)))
        .collect::<Vec<_>>();

        let mut groups = Vec::new();
        if let Some(page) = self.page {
            groups.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .child(glyph("icons/file-text.svg", 11., p.faint))
                    .child(div().min_w_0().max_w_full().truncate().child(page))
                    .into_any_element(),
            );
        }
        if !dates.is_empty() {
            groups.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(dates)
                    .into_any_element(),
            );
        }
        if self.block > 0 {
            groups.push(div().child(format!("#{}", self.block)).into_any_element());
        }
        if !ancestors.is_empty() {
            groups.push(
                div()
                    .min_w_0()
                    .max_w_full()
                    .truncate()
                    .child(ancestors)
                    .into_any_element(),
            );
        }
        if let Some(time) = activity_time {
            groups.push(div().max_w_full().truncate().child(time).into_any_element());
        }

        let mut parts = Vec::new();
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                parts.push(separator(p));
            }
            parts.push(group);
        }
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(rgb(p.faint))
            .children(parts)
    }
}

fn separator(p: Palette) -> AnyElement {
    div()
        .size(px(3.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(p.line))
        .into_any_element()
}

#[derive(Clone, Copy)]
enum DateTone {
    Planned,
    Due,
    Overdue,
}

/// A SCHEDULED or DEADLINE date as a labelled capsule, tinted by how urgent it is.
#[derive(IntoElement)]
struct DateChip {
    kind: PlanningKind,
    date: NaiveDate,
    tone: DateTone,
    today: NaiveDate,
    locale: Locale,
    palette: Palette,
}

impl RenderOnce for DateChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let (ink, bg) = match self.tone {
            DateTone::Planned => (p.blue_ink, p.blue_tint),
            DateTone::Due => (p.warning_ink, mixed_color(p.canvas, p.amber, 0.16)),
            DateTone::Overdue => (p.red, mixed_color(p.canvas, p.red, 0.1)),
        };
        let label = match self.kind {
            PlanningKind::Scheduled => self.locale.text("scheduled-label"),
            PlanningKind::Deadline => self.locale.text("deadline-label"),
        };
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(18.))
            .px(px(5.))
            .rounded(px(4.))
            .bg(rgb(bg))
            .text_color(rgb(ink))
            .child(
                div()
                    .text_size(px(9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba((ink << 8) | 0xC0))
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.locale.task_date(self.date, self.today)),
            )
    }
}
