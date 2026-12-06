use chrono::NaiveDate;
use logseq_graph::domain::{PageVersion, PlanningKind, Priority, RootedSnapshot, TaskMarker};

use super::{BlockFold, Repeat, TaskId};

/// A single edit a caller asks [`super::TaskStore`] to apply to a task.
pub enum Change {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
    Planning(PlanningKind, Option<NaiveDate>),
    /// Set or clear the repetition of one planning stamp, keeping its day and time.
    ///
    /// A repetition needs a stamp to live in, so `Some` on a field that has no date is reported as
    /// [`TaskEditError::RepeatNeedsDate`] instead of writing a date the user did not ask for.
    Repeat(PlanningKind, Option<Repeat>),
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
    RepeatNeedsDate,
}

/// Why a write addressed by a task reference was refused: the reference names no task any more.
///
/// The reference is one a read returned, so the answer is the caller's to act on — list again and
/// name the task from the fresh list — rather than a failure of the graph.
#[derive(Debug)]
pub struct StaleReference;

impl std::fmt::Display for StaleReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("That task reference expired; list the task again.")
    }
}

impl std::error::Error for StaleReference {}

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
            Self::RepeatNeedsDate => "Give the task a date before making it repeat.",
        })
    }
}

impl std::error::Error for TaskEditError {}
