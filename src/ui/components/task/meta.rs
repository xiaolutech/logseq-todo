use chrono::{DateTime, Local, NaiveDate};
use gpui::{
    App, ElementId, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb, rgba,
};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    tooltip::Tooltip,
};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::{DateKind, Planned, Repeat, View};

use super::{
    TaskAction,
    marker::StatusPill,
    planning::{DateAnchor, PlanningMenu},
};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mix, mixed_color};
use crate::ui::widgets::glyph;

/// The planning information aligned under a task's title.
#[derive(IntoElement)]
pub(super) struct TaskMeta {
    /// The row this metadata belongs to; date chips need it for a unique hover id.
    pub row: usize,
    pub scheduled: Option<Planned>,
    pub deadline: Option<Planned>,
    pub view: View,
    pub view_date: Option<(NaiveDate, DateKind)>,
    /// The written repetition, whichever planning field carries it.
    ///
    /// Logseq allows one on each field; the row shows the one that decides when the task comes
    /// back, and the planned field wins because it is the day the task's own schedule counts from.
    pub repeat: Option<Repeat>,
    /// The repeater token as the block wrote it, `/…` warning suffix included.
    ///
    /// The parts above drop that suffix, so the hover text takes the spelling from here and what
    /// the reader sees matches the file.
    pub repeat_token: Option<String>,
    pub active: bool,
    pub activity_time: Option<i64>,
    pub today: NaiveDate,
    pub due_soon_days: i64,
    pub locale: Locale,
    pub palette: Palette,
    pub on_change: Option<EventHandler<TaskAction>>,
}

impl RenderOnce for TaskMeta {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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
                    (
                        DateKind::Scheduled,
                        self.scheduled.map(|planned| (planned.day, planned.time)),
                    ),
                    (
                        DateKind::Deadline,
                        self.deadline.map(|planned| (planned.day, planned.time)),
                    ),
                    (
                        DateKind::Written,
                        self.view_date
                            .filter(|(_, kind)| *kind == DateKind::Written)
                            .map(|(date, _)| (date, None)),
                    ),
                ]
                .into_iter()
                .filter_map(|(kind, stamp)| {
                    let (date, time) = stamp?;
                    let tag = TaskDate {
                        kind,
                        row: self.row,
                        date,
                        time,
                        matching_view: (self.view_date == Some((date, kind))).then_some(self.view),
                        active: self.active,
                        today: self.today,
                        due_soon_days: self.due_soon_days,
                        locale: self.locale,
                        palette: p,
                        preset: None,
                    };
                    let (key, planning) = match kind {
                        DateKind::Scheduled => ("row-scheduled-tag", PlanningKind::Scheduled),
                        DateKind::Deadline => ("row-deadline-tag", PlanningKind::Deadline),
                        DateKind::Written => return Some(tag.into_any_element()),
                    };
                    if let Some(on_change) = &self.on_change {
                        let trigger = Button::new(key)
                            .xsmall()
                            .ghost()
                            .compact()
                            .h(px(18.))
                            .px_0()
                            .accessibility_label(self.locale.planned_date(planning, date, time))
                            .child(tag);
                        Some(
                            div()
                                .id(key)
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    PlanningMenu {
                                        id: (key, self.row).into(),
                                        kind: planning,
                                        current: Some(date),
                                        today: self.today,
                                        locale: self.locale,
                                        palette: p,
                                        on_change: on_change
                                            .map(move |day| TaskAction::Planning(planning, day)),
                                        open: None,
                                        open_calendar: false,
                                        on_open_change: None,
                                    }
                                    .attach(
                                        trigger,
                                        DateAnchor::Tag(px(0.)),
                                        window,
                                        cx,
                                    ),
                                )
                                .into_any_element(),
                        )
                    } else {
                        Some(tag.into_any_element())
                    }
                }),
            )
            .when_some(self.repeat, |el, repeat| {
                el.child(TaskRepeat {
                    repeat,
                    token: self.repeat_token.clone(),
                    locale: self.locale,
                    palette: p,
                })
            })
            .when_some(activity_time, |el, time| el.child(time))
    }
}

/// How many of a task's subtasks are complete: a pill the size of the status pill above it,
/// filled by the finished share, turning green when all are done. It is read-only.
#[derive(IntoElement)]
pub(super) struct TaskProgress {
    pub done: usize,
    pub total: usize,
    pub palette: Palette,
}

impl RenderOnce for TaskProgress {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let width = StatusPill::width(window);
        let finished = self.done >= self.total;
        let share = if self.total == 0 {
            0.
        } else {
            self.done.min(self.total) as f32 / self.total as f32
        };
        div()
            .debug_selector(|| "task-progress".into())
            .relative()
            .w(width)
            .h(px(17.))
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .border_color(rgb(if finished {
                mixed_color(p.canvas, p.green_ink, 0.45)
            } else {
                p.line
            }))
            .overflow_hidden()
            .when(share > 0., |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h_full()
                        .w((width - px(2.)) * share)
                        .rounded_l(px(8.))
                        .when(finished, |el| el.rounded_r(px(8.)))
                        .bg(mix(p.canvas, p.green, 0.22)),
                )
            })
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(Tokens::TEXT_TINY)
                    .line_height(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if finished { p.green_ink } else { p.ink }))
                    .child(format!("{}/{}", self.done, self.total)),
            )
    }
}

/// A repetition, said in words: the glyph carries "this comes back", the words say how often.
///
/// A row shows it only when the block wrote one, and never as a bare spelling: `.+1w` means
/// nothing to a reader who has not learned Logseq's repeater grammar, which is most readers of a
/// task list. The spelling stays available on hover, where the reader who wants it will look.
#[derive(IntoElement)]
pub(super) struct TaskRepeat {
    pub repeat: Repeat,
    /// The token as written; falls back to the canonical spelling when the row has none.
    pub token: Option<String>,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for TaskRepeat {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let token = self.token.unwrap_or_else(|| self.repeat.spelling());
        let tooltip = self.locale.repeat_tooltip(self.repeat, &token);
        div()
            .id(ElementId::Name(
                format!("task-repeat-{}", self.repeat.spelling()).into(),
            ))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(Tokens::SPACE_4)
            .text_size(Tokens::TEXT_SMALL)
            .line_height(px(16.))
            .text_color(rgb(p.muted))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .child(glyph("icons/repeat.svg", 10., p.faint))
            .child(self.locale.repeat_rhythm(self.repeat))
    }
}

/// A localized planning chip. Urgency is shared by task rows and task details.
#[derive(IntoElement)]
pub(super) struct TaskDate {
    pub kind: DateKind,
    /// The row this chip sits in, so its hover id is unique.
    pub row: usize,
    pub date: NaiveDate,
    /// The start time the planning stamp wrote, if any.
    pub time: Option<(u8, u8)>,
    pub matching_view: Option<View>,
    pub active: bool,
    pub today: NaiveDate,
    pub due_soon_days: i64,
    pub locale: Locale,
    pub palette: Palette,
    pub preset: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DateTone {
    Overdue,
    DueSoon,
    Today,
    ViewDate,
    Plain,
}

fn date_tone(
    active: bool,
    kind: DateKind,
    days: i64,
    due_soon_days: i64,
    matching_view: bool,
) -> DateTone {
    if active && days < 0 {
        DateTone::Overdue
    } else if active && kind == DateKind::Deadline && days <= due_soon_days {
        DateTone::DueSoon
    } else if active && days == 0 {
        DateTone::Today
    } else if matching_view {
        DateTone::ViewDate
    } else {
        DateTone::Plain
    }
}

impl RenderOnce for TaskDate {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let days = (self.date - self.today).num_days();
        // A deadline carries the urgency; "today" is only calm when it is a plan, not a due date.
        // Overdue first, then every deadline within `due_soon_days` — today included — so the
        // colour warms as the deadline approaches instead of dropping back to blue at day zero.
        let emphasis = if self.matching_view.is_some() { 48 } else { 20 };
        let (tone, tint, relative) = match date_tone(
            self.active,
            self.kind,
            days,
            self.due_soon_days,
            self.matching_view.is_some(),
        ) {
            DateTone::Overdue => (
                p.red,
                Some(rgba(p.red << 8 | emphasis)),
                Some(self.locale.count("overdue-days", (-days) as usize)),
            ),
            DateTone::DueSoon => (
                p.amber,
                Some(rgba(p.amber << 8 | emphasis)),
                Some(match days {
                    0 => self.locale.text("today"),
                    1 => self.locale.text("tomorrow"),
                    _ => self.locale.count("days-from-now", days as usize),
                }),
            ),
            DateTone::Today => (
                p.blue,
                Some(if self.matching_view.is_some() {
                    rgba(p.blue << 8 | emphasis)
                } else {
                    rgb(p.blue_tint)
                }),
                Some(self.locale.text("today")),
            ),
            DateTone::ViewDate => (p.blue, Some(rgba(p.blue << 8 | emphasis)), None),
            DateTone::Plain => (p.muted, None, None),
        };
        let (kind, prefix, icon, tooltip) = match self.kind {
            DateKind::Scheduled => (
                "scheduled",
                "scheduled-short",
                "icons/calendar.svg",
                self.locale
                    .planned_date(PlanningKind::Scheduled, self.date, self.time),
            ),
            DateKind::Deadline => (
                "deadline",
                "deadline-short",
                "icons/flag.svg",
                self.locale
                    .planned_date(PlanningKind::Deadline, self.date, self.time),
            ),
            DateKind::Written => (
                "journal",
                "journal-short",
                "icons/pencil.svg",
                self.locale.journal(self.date),
            ),
        };
        let tooltip = match self.matching_view {
            Some(view) => self.locale.view_date_tooltip(self.kind, view, tooltip),
            None => tooltip,
        };
        let prefix = self.locale.text(prefix);
        let label = self
            .preset
            .map(|key| self.locale.text(key))
            .or(relative)
            .unwrap_or_else(|| self.locale.task_date(self.date, self.today));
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
            .text_color(rgb(if self.matching_view.is_some() {
                p.ink
            } else {
                tone
            }))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        if let Some(tint) = tint {
            chip = chip
                .bg(tint)
                .px(px(5.))
                .py(px(1.))
                .rounded(Tokens::RADIUS_MD);
        }
        let matching_view = self.matching_view.is_some();
        chip.debug_selector(move || match self.preset {
            Some(preset) => format!("date-option-{preset}"),
            None if matching_view => format!("view-date-{kind}"),
            None => format!("date-tag-{kind}"),
        })
        .child(glyph(icon, 10., tone))
        .child(format!("{prefix} {label}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{DateTone, date_tone};
    use logseq_todo::tasks::DateKind;

    #[test]
    fn deadline_amber_threshold_follows_due_soon_days() {
        assert_eq!(
            date_tone(true, DateKind::Deadline, 2, 2, false),
            DateTone::DueSoon
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, 3, 2, false),
            DateTone::Plain
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, 5, 5, false),
            DateTone::DueSoon
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, 6, 5, false),
            DateTone::Plain
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, 0, 0, false),
            DateTone::DueSoon
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, 1, 0, false),
            DateTone::Plain
        );
        assert_eq!(
            date_tone(true, DateKind::Deadline, -1, 2, false),
            DateTone::Overdue
        );
        assert_eq!(
            date_tone(true, DateKind::Scheduled, 2, 5, false),
            DateTone::Plain
        );
    }
}
