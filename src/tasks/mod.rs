//! The task model behind the interface.
//!
//! The module is split by responsibility — the task itself, the store that reads and writes the
//! graph, the view predicates, and the edit types — behind a single facade. Every caller keeps
//! importing `logseq_todo::tasks::{...}`, so the split stays invisible outside this directory.

mod cards;
mod change;
mod store;
mod task;
mod view;

pub use cards::{Card, CardDeck};
pub use change::{
    BlockAt, BlockEdit, Change, SourceAssignment, StaleReference, StatusUndo, TaskEditError,
    stale_page, write_error, write_state,
};
pub use logseq_graph::domain::{Cadence, RepeatUnit};
pub use store::{CreateResult, NewTaskParent, PartialCreate, TaskStore};
pub use task::{
    BlockFold, ChildBullet, DateKind, OutlineEntry, Planned, Repeat, RepeatEvery, Tag, Task,
    TaskId, TaskSearch,
};
pub use view::{Horizon, View, status_group};

/// Helpers shared by the crate's own tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::path::{Path, PathBuf};

    /// Assert that no app bookkeeping property has entered any Markdown file under `root`.
    pub(crate) fn assert_no_app_properties(root: &Path) {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "md") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(root, &mut files);
        files.sort();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            for property in ["id::", "source::", "op::"] {
                assert!(
                    !text.contains(property),
                    "{property} appeared in the no-UID graph ({}):\n{text}",
                    path.display()
                );
            }
        }
    }
}
