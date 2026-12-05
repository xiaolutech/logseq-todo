use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::tooltip::Tooltip;
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{DateKind, TaskId};

use super::{CalendarEntry, CalendarEvent};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mixed_color};
use crate::ui::widgets::glyph;

pub(super) const CHIP_HEIGHT: f32 = 20.;
pub(super) const CHIP_GAP: f32 = 2.;

/// What every chip on screen shares, so day containers only choose which entries to show.
#[derive(Clone)]
pub(super) struct TaskChips {
    pub selected: Option<TaskId>,
    pub completable: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub events: EventHandler<CalendarEvent>,
}

impl TaskChips {
    pub(super) fn chip(&self, entry: &CalendarEntry) -> TaskChip {
        TaskChip {
            entry: entry.clone(),
            selected: self.selected.as_ref() == Some(&entry.id),
            completable: self.completable,
            locale: self.locale,
            palette: self.palette,
            events: self.events.clone(),
        }
    }
}

/// A task on a calendar day: clicking selects it, its circle completes it.
#[derive(IntoElement)]
pub(super) struct TaskChip {
    entry: CalendarEntry,
    selected: bool,
    completable: bool,
    locale: Locale,
    palette: Palette,
    events: EventHandler<CalendarEvent>,
}

impl RenderOnce for TaskChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p, task) = (self.locale, self.palette, self.entry);
        let index = task.index;
        let done = task.status == TaskMarker::Done;
        let written = task.kind == DateKind::Written;
        let deadline = task.kind == DateKind::Deadline;
        let title = if task.untitled {
            lang.text("untitled-task").into()
        } else {
            task.title
        };
        let label = if deadline {
            format!("{}: {title}", lang.text("deadline")).into()
        } else if written {
            format!("{}: {title}", lang.text("written")).into()
        } else {
            title.clone()
        };
        let color = if done {
            p.muted
        } else if deadline {
            p.warning_ink
        } else if written {
            p.faint
        } else {
            p.blue_ink
        };
        let bg = if done || written {
            p.hover
        } else if deadline {
            mixed_color(p.panel, p.amber, 0.17)
        } else {
            p.blue_tint
        };
        div()
            .id(("calendar-chip", index))
            .mb(px(CHIP_GAP))
            .h(px(CHIP_HEIGHT))
            .flex()
            .items_center()
            .gap_1()
            .rounded_sm()
            .px_1()
            .bg(rgb(if self.selected { p.selected } else { bg }))
            .text_color(rgb(color))
            .text_size(Tokens::TEXT_SMALL)
            .cursor_pointer()
            .hover(move |el| el.bg(rgb(mixed_color(bg, p.selected, 0.55))))
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .on_click(
                self.events
                    .stopping_listener(CalendarEvent::SelectTask(task.id.clone())),
            )
            .child(
                div()
                    .id("calendar-complete")
                    .debug_selector(move || format!("calendar-complete-{index}"))
                    .size(px(13.))
                    .rounded_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(rgb(if done { p.green } else { color }))
                    .when(done, |el| {
                        el.bg(rgb(p.green))
                            .child(glyph("icons/check.svg", 9., p.canvas))
                    })
                    .when(self.completable, |el| {
                        el.on_click(
                            self.events
                                .stopping_listener(CalendarEvent::CompleteTask(task.id)),
                        )
                    }),
            )
            .when(deadline, |el| el.child(glyph("icons/flag.svg", 9., color)))
            .when(written, |el| el.child(glyph("icons/pencil.svg", 9., color)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(done, |el| el.line_through())
                    .child(title),
            )
    }
}
