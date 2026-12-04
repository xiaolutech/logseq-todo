use chrono::NaiveDate;
use logseq_graph::domain::{PageVersion, PlanningKind, Priority, RootedSnapshot, TaskMarker};

use super::{BlockFold, TaskId};

/// A single edit a caller asks [`super::TaskStore`] to apply to a task.
pub enum Change {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
    Planning(PlanningKind, Option<NaiveDate>),
    Title(String),
    FoldBlock(BlockFold, bool),
    Undo(Box<StatusUndo>),
}

/// Enough state to restore a status change that Logseq answered with a follow-up write.
#[derive(Clone, Debug)]
pub struct StatusUndo {
    pub(super) before: String,
    pub(super) after: RootedSnapshot,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SourceAssignment {
    pub id: TaskId,
    pub(super) undo_rebase: Option<(PageVersion, RootedSnapshot)>,
}

impl SourceAssignment {
    pub fn rebase_undo(&self, undo: &mut StatusUndo) {
        if let Some((before, after)) = &self.undo_rebase
            && undo.after.version() == before
            && undo.after.page() == after.page()
            && undo.after.root().child_path() == after.root().child_path()
        {
            undo.after = after.clone();
        }
    }
}

#[derive(Debug)]
pub enum TaskEditError {
    InvalidTitle,
    Stale,
    Metadata,
}

/// Why an edit or delete of one note bullet was refused.
///
/// A note is addressed by the durable id its bullet states, so the failures a caller can act on
/// are about the target rather than the text: the id is dead, names several blocks, or names a
/// task that the task tools own.
#[derive(Debug)]
pub enum BulletEditError {
    NotFound,
    Ambiguous(Vec<String>),
    IsTask,
    Multiline,
    InvalidText,
    Stale,
}

impl std::fmt::Display for BulletEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("No bullet with that id; list the task again."),
            Self::Ambiguous(pages) => write!(
                f,
                "That id names a bullet on more than one page: {}.",
                pages.join(", ")
            ),
            Self::IsTask => f.write_str("That bullet is a task; use the task tools for it."),
            Self::Multiline => f.write_str(
                "That bullet has multiple lines; edit_bullet only replaces single-line notes.",
            ),
            Self::InvalidText => f.write_str("Enter one non-empty line of note text."),
            Self::Stale => f.write_str(
                "This bullet changed in Logseq. Refresh the graph before editing it again.",
            ),
        }
    }
}

impl std::error::Error for BulletEditError {}

impl std::fmt::Display for TaskEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidTitle => "Enter non-empty task text.",
            Self::Stale => {
                "This task changed in Logseq. Refresh the graph before editing it again."
            }
            Self::Metadata => {
                "Change priority or dates with the dedicated controls, not in task text."
            }
        })
    }
}

impl std::error::Error for TaskEditError {}
