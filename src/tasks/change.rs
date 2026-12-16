use anyhow::Error;
use chrono::NaiveDate;
use logseq_graph::domain::{PageVersion, PlanningKind, Priority, RootedSnapshot, TaskMarker};
use logseq_graph::engine::{WriteError, WriteState};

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
    /// Edit the task's outline the way an outliner does.
    Block(BlockEdit),
}

/// A block of a task's outline, named by its index in [`super::Task::outline`] and the text that
/// index was read with, so a write never lands on a block that moved into its place meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockAt {
    pub index: usize,
    pub text: String,
}

/// One outliner edit under a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockEdit {
    /// Replace the block's own text, keeping its children and identity.
    Text(BlockAt, String),
    /// Add a block as the next sibling of another one.
    InsertAfter(BlockAt, String),
    /// Add a block as the task's last child.
    Append(String),
    /// Delete a block that has no children.
    Remove(BlockAt),
    /// Make the block the last child of its previous sibling.
    Indent(BlockAt),
    /// Make the block the next sibling of its parent, which must not be the task itself.
    Outdent(BlockAt),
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

/// The graph error behind a failed edit, if the graph reported one.
///
/// The graph library answers whether a failed write may have changed the file, but an edit reaches
/// the interface through `anyhow`, which can carry the graph error under a later context layer.
/// Walking the chain rather than looking only at the outermost error is what keeps a wrapped graph
/// error from being read as "nothing was written" — an answer the user cannot recover from by
/// retrying.
pub fn write_error(error: &Error) -> Option<&WriteError> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<WriteError>())
}

/// Whether a failed edit may already have changed the page file.
///
/// A failure that names no graph error happened before any file commit, so it is unwritten.
pub fn write_state(error: &Error) -> WriteState {
    write_error(error).map_or(WriteState::Unwritten, WriteError::write_state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use logseq_graph::index::IndexError;
    use std::path::PathBuf;

    fn changed_after_write() -> WriteError {
        WriteError::IndexAfterWrite {
            page: "Tasks".to_owned(),
            path: PathBuf::from("/graphs/work/pages/Tasks.md"),
            cause: IndexError::Entropy {
                reason: "no entropy".to_owned(),
            },
        }
    }

    #[test]
    fn a_failed_write_is_classified_by_whether_the_file_changed() {
        assert_eq!(
            write_state(&Error::new(changed_after_write())),
            WriteState::FileChanged
        );
        assert_eq!(
            write_state(&Error::new(TaskEditError::Stale)),
            WriteState::Unwritten
        );
    }

    #[test]
    fn a_graph_error_is_found_under_a_context_layer() {
        // `store.edit` may attach context to the error on any future path; the answer must not
        // depend on which layer the graph error happens to sit at.
        let error = Error::new(changed_after_write()).context("while editing the task");
        assert_eq!(write_state(&error), WriteState::FileChanged);
    }
}
