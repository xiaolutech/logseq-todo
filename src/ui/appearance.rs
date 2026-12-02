mod calendar;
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

const MACOS_TITLEBAR: bool = cfg!(target_os = "macos");
const TITLEBAR_HEIGHT: gpui::Pixels = gpui::px(34.);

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
    },
    Completed(usize),
}

impl Entry {
    pub(super) fn task_index(self) -> Option<usize> {
        match self {
            Self::Task { index } => Some(index),
            _ => None,
        }
    }

    /// The task index this entry stands for, and whether it stands for a section header.
    pub(super) fn anchor(self) -> Option<(usize, bool)> {
        match self {
            Self::Task { index } => Some((index, false)),
            Self::Section { first, .. } => Some((first, true)),
            _ => None,
        }
    }
}
