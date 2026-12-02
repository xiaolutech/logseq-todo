use gpui::prelude::*;
use gpui_component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{presentation::STATUS_ORDER, tasks::status_group};

use super::TaskAction;
use crate::locale::Locale;
use crate::ui::events::EventHandler;

pub(in crate::ui) fn task_menu_item(
    label: String,
    checked: bool,
    change: TaskAction,
    on_change: &EventHandler<TaskAction>,
) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .checked(checked)
        .on_click(on_change.listener(change))
}

/// Opens every Logseq status from `trigger`, checking the group `status` belongs to.
pub(super) fn status_menu(
    status: TaskMarker,
    trigger: Button,
    on_change: &EventHandler<TaskAction>,
) -> impl IntoElement + use<> {
    let on_change = on_change.clone();
    trigger.dropdown_menu(move |menu, _, _| {
        STATUS_ORDER.into_iter().fold(menu, |menu, marker| {
            menu.item(task_menu_item(
                marker.as_str().to_owned(),
                status_group(status) == marker,
                TaskAction::Status(marker),
                &on_change,
            ))
        })
    })
}

/// Opens A/B/C and "no priority" from `trigger`, checking `priority`.
pub(super) fn priority_menu(
    priority: Option<Priority>,
    trigger: Button,
    locale: Locale,
    on_change: &EventHandler<TaskAction>,
) -> impl IntoElement + use<> {
    let on_change = on_change.clone();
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
                TaskAction::Priority(choice),
                &on_change,
            ))
        })
    })
}
