//! Task presentation components.

mod bullet;
mod children;
mod details;
mod fold;
mod highlight;
mod marker;
mod menu;
mod meta;
mod open;
mod outline;
mod priority;
mod row;
mod source;
mod title;

use logseq_graph::domain::{Priority, TaskMarker};

pub(in crate::ui) use details::{TaskDetails, TaskDetailsEvent};
#[cfg(test)]
pub(in crate::ui) use menu::task_menu_item;
pub(in crate::ui) use outline::OutlineRow;
pub(in crate::ui) use row::{RowMotion, TaskRow, TaskRowEvent};

/// Bind the task-specific keys (the compact priority picker). Called once at startup.
pub(in crate::ui) fn init(cx: &mut gpui::App) {
    menu::init(cx);
}

/// An edit a task control asks for; the caller decides which task it applies to.
#[derive(Clone, Copy)]
pub(in crate::ui) enum TaskAction {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
}
