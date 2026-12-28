//! Task presentation components.

mod actions;
mod block_text;
mod bullet;
mod children;
mod details;
mod fence;
mod fold;
mod highlight;
mod marker;
mod menu;
mod meta;
mod open;
mod outline;
mod planning;
mod priority;
mod row;
mod source;
mod title;

use chrono::NaiveDate;
use gpui::ElementId;
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Repeat, RepeatUnit, Task};

/// The field that carries a task's repetition, and the repetition itself.
///
/// The planned field decides when the task comes back, so it owns the repetition; a task that
/// repeats on its deadline alone still reads as repeating, and an edit goes where the fact is.
/// With neither stamped, the legend is the planned field, so a reader who picks a rhythm and a
/// date in that order finds the two on the same field.
pub(in crate::ui) fn repeat_target(task: &Task) -> (PlanningKind, Option<Repeat>) {
    let planned = task.planned(PlanningKind::Scheduled);
    let deadline = task.planned(PlanningKind::Deadline);
    match (planned, deadline) {
        (Some(planned), _) if planned.repeat.is_some() => (PlanningKind::Scheduled, planned.repeat),
        (_, Some(deadline)) if deadline.repeat.is_some() => {
            (PlanningKind::Deadline, deadline.repeat)
        }
        (None, Some(_)) => (PlanningKind::Deadline, None),
        _ => (PlanningKind::Scheduled, None),
    }
}

pub(in crate::ui) use block_text::BlockText;
#[cfg(test)]
pub(in crate::ui) use block_text::{Piece, pieces};
pub(in crate::ui) use children::{ChildPreview, PreviewLine, PreviewTask};
pub(in crate::ui) use details::{MetaField, RepeatEditorAction, TaskDetails, TaskDetailsEvent};
#[cfg(test)]
pub(in crate::ui) use menu::task_menu_item;
pub(in crate::ui) use outline::{BlockTarget, OUTLINE_BLOCK_CONTEXT, OutlineDraft, OutlineRow};
pub(in crate::ui) use row::{RowMotion, TaskRow, TaskRowEvent};

/// The row action pickers a selected row can open from the keyboard or its context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum RowPicker {
    Status,
    Priority,
    Scheduled,
    Deadline,
}

/// Identifies one task control's popover state so the list, the detail outline and the detail
/// header never share a picker's cursor or open state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum PickerKey {
    Row(usize),
    Outline(usize),
    Detail,
}

impl PickerKey {
    /// The element id a popover's keyed state lives under.
    pub(super) fn element_id(self, name: &'static str) -> ElementId {
        match self {
            Self::Outline(index) => ElementId::named_usize(format!("outline-{name}"), index),
            Self::Row(index) => ElementId::named_usize(name, index),
            Self::Detail => ElementId::named_usize(name, usize::MAX),
        }
    }

    /// The element id a row control uses: unique in an outline where the list stays rendered
    /// beside it.
    pub(super) fn button_id(self, name: &'static str) -> ElementId {
        match self {
            Self::Outline(index) => ElementId::named_usize(format!("outline-{name}"), index),
            _ => name.into(),
        }
    }

    /// Whether this key belongs to the detail header, whose priority menu opens inline.
    pub(super) fn is_detail(self) -> bool {
        matches!(self, Self::Detail)
    }
}

/// Which row picker is drawn open, and whether a date picker opened straight into its calendar
/// (the context menu's “Pick date…”).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) struct RowPickerOpen {
    pub picker: RowPicker,
    pub calendar: bool,
}
pub(in crate::ui) use source::Crumb;

/// Bind the task-specific keys (the compact priority picker). Called once at startup.
pub(in crate::ui) fn init(cx: &mut gpui::App) {
    menu::init(cx);
    planning::init(cx);
}

/// An edit a task control asks for; the caller decides which task it applies to.
#[derive(Clone, Copy)]
pub(in crate::ui) enum TaskAction {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
    Planning(PlanningKind, Option<NaiveDate>),
    /// Set or clear the task's repetition on one planning field.
    ///
    /// The control that opens the picker resolves the field, because it is the one holding the
    /// task: a reader picking "weekly" means "this task comes back weekly", and the field that
    /// carries the task's own schedule is the field that repeats.
    Repeat(
        PlanningKind,
        Option<(logseq_todo::tasks::Cadence, u32, RepeatUnit)>,
    ),
}
