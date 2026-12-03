use gpui::{div, prelude::*, px};
use gpui_component::{
    Side, Theme,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{presentation::STATUS_ORDER, tasks::status_group};

use super::TaskAction;
use super::priority::priority_tag;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;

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

/// One priority choice: the tag it would put in the row, then the choice's name. The menu draws
/// the check for the applied choice itself, on the right so the tag leads every row.
fn priority_menu_item(
    priority: Option<Priority>,
    label: String,
    checked: bool,
    on_change: &EventHandler<TaskAction>,
) -> PopupMenuItem {
    PopupMenuItem::element({
        let label = label.clone();
        move |_, cx| {
            let palette = Palette::new(Theme::global(cx).is_dark());
            div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .items_center()
                .gap(px(8.))
                .child(priority_tag(priority, palette))
                .child(
                    div()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(label.clone()),
                )
        }
    })
    .accessibility_label(label)
    .checked(checked)
    .on_click(on_change.listener(TaskAction::Priority(priority)))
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
    let named = locale.text("priority");
    trigger.dropdown_menu(move |menu, _, _| {
        [
            None,
            Some(Priority::A),
            Some(Priority::B),
            Some(Priority::C),
        ]
        .into_iter()
        .fold(menu.check_side(Side::Right), |menu, choice| {
            let label = choice.map_or_else(
                || none.clone(),
                |priority| format!("{named} {}", priority.as_str()),
            );
            menu.item(priority_menu_item(
                choice,
                label,
                choice == priority,
                &on_change,
            ))
        })
    })
}
