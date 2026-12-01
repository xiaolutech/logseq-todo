mod chrome;
mod details;
mod heading;
mod highlight;
mod list;
mod row;
mod sidebar;
mod theme;
mod widgets;

use super::Group;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Section {
        section: Group,
        first: usize,
        count: usize,
        gap: bool,
    },
    Activity {
        known: bool,
        gap: bool,
    },
    Task {
        index: usize,
        ordinal: usize,
    },
    Completed(usize),
}

impl Entry {
    pub(super) fn task_index(self) -> Option<usize> {
        match self {
            Self::Task { index, .. } => Some(index),
            _ => None,
        }
    }
}
