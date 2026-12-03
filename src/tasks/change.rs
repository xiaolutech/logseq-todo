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
