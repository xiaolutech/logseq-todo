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
