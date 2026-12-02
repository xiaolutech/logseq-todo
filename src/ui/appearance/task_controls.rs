use gpui::prelude::*;
use gpui_component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::domain::Priority;
use logseq_todo::{
    presentation::STATUS_ORDER,
    tasks::{Task, TaskId, status_group},
};

use super::actions::{TaskAction, ViewAction, ViewActions};
use crate::locale::Locale;

pub(in crate::ui) fn task_menu_item(
    label: String,
    checked: bool,
    id: TaskId,
    change: TaskAction,
    actions: &ViewActions,
) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .checked(checked)
        .on_click(actions.listener(ViewAction::EditTask(id, change)))
}

pub(super) fn status_menu(task: &Task, trigger: Button, actions: &ViewActions) -> impl IntoElement {
    let status = task.status;
    let id = task.id().clone();
    let actions = actions.clone();
    trigger.dropdown_menu(move |menu, _, _| {
        STATUS_ORDER.into_iter().fold(menu, |menu, marker| {
            menu.item(task_menu_item(
                marker.as_str().to_owned(),
                status_group(status) == marker,
                id.clone(),
                TaskAction::Status(marker),
                &actions,
            ))
        })
    })
}

pub(super) fn priority_menu(
    task: &Task,
    trigger: Button,
    locale: Locale,
    actions: &ViewActions,
) -> impl IntoElement {
    let priority = task.priority();
    let id = task.id().clone();
    let actions = actions.clone();
    let none = locale.text("no-priority");
    trigger.dropdown_menu(move |menu, _, _| {
        [
            None,
            Some(Priority::A),
            Some(Priority::B),
            Some(Priority::C),
        ]
        .into_iter()
        .fold(menu, |menu, choice| {
            menu.item(task_menu_item(
                choice.map_or_else(
                    || none.to_owned(),
                    |priority| format!("⚑ {}", priority.as_str()),
                ),
                choice == priority,
                id.clone(),
                TaskAction::Priority(choice),
                &actions,
            ))
        })
    })
}
