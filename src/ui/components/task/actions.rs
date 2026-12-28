//! The hover/focus action cluster shared by a list row and a detail outline sub-task row.

use chrono::NaiveDate;
use gpui::{
    App, IntoElement, MouseButton, RenderOnce, SharedString, Window, div, prelude::*, px, rgb,
};
use gpui_component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::Task;

use super::planning::{DateAnchor, PlanningMenu};
use super::priority::{PRIORITY_WIDTH, PriorityChip, PriorityGhostChip};
use super::{PickerKey, RowPicker, RowPickerOpen, TaskAction};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;

/// How the cluster takes space and reveals itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowActionsReveal {
    /// A list row: the priority slot keeps its column at rest, the date icons appear on hover or
    /// focus.
    Inline,
    /// An outline row: the whole cluster overlays the row end and appears on hover or focus, so it
    /// never narrows the title in the detail pane.
    Overlay,
}

/// Which picker a row's controls have open, so an uncontrolled outline picker keeps its own
/// cluster visible after keyboard focus moves into the popover.
#[derive(Default)]
struct OpenPicker {
    picker: Option<RowPicker>,
}

/// The scheduled, deadline and priority controls at the end of a row.
///
/// A list row and an outline sub-task row share the same controls and popovers; only the picker
/// identity, the hover group and the selector prefix differ, so the two cannot drift apart.
#[derive(IntoElement)]
pub(super) struct RowActions {
    /// Unique across the list, the outline and the detail header: keys each picker's state.
    pub key: PickerKey,
    /// The hover group the row's controls reveal on.
    pub group: SharedString,
    /// Selector prefix: `""` for a list row, `"outline-"` for an outline row.
    pub debug_prefix: &'static str,
    pub reveal: RowActionsReveal,
    pub task: Task,
    pub selected: bool,
    pub editable: bool,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
    /// The picker the host opened for this row; `None` lets each popover keep its own state.
    pub picker: Option<RowPickerOpen>,
    /// Heard when a popover opens or closes; `None` leaves an outline row's pickers uncontrolled.
    pub on_picker: Option<EventHandler<(RowPicker, bool)>>,
    pub on_change: EventHandler<TaskAction>,
    /// The pencil that enters the task editor; a list row carries it, an outline row edits its
    /// title in place instead.
    pub on_edit: Option<EventHandler<()>>,
    /// Whether the row is hovered. An overlay cluster reveals from row hover state instead of
    /// leaving invisible hitboxes over the title.
    pub hovered: bool,
    /// The fallback for a click on the hidden overlay at rest: it edits the title the row covers.
    pub on_shield_click: Option<EventHandler<()>>,
}

impl RenderOnce for RowActions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let RowActions {
            key,
            group,
            debug_prefix: prefix,
            reveal,
            task,
            selected,
            editable,
            today,
            locale: lang,
            palette: p,
            picker: open_picker,
            on_picker,
            on_change: edit,
            on_edit,
            hovered,
            on_shield_click: shield_click,
        } = self;
        let overlay = reveal == RowActionsReveal::Overlay;
        let priority = task.priority();
        let controlled = on_picker.is_some();
        let is_open = move |kind: RowPicker| open_picker.is_some_and(|p| p.picker == kind);
        let focus = window.use_keyed_state(key.element_id("row-actions-focus"), cx, |_, cx| {
            cx.focus_handle()
        });
        let open_state = window.use_keyed_state(key.element_id("row-actions-open"), cx, |_, _| {
            OpenPicker::default()
        });
        let focus = focus.read(cx).clone();
        let focus_inside = focus.contains_focused(window, cx);
        let local_open = open_state.read(cx).picker.is_some();
        let picker_open = open_picker.is_some() || local_open;
        let revealed = hovered || focus_inside || picker_open;
        let open_change = |picker: RowPicker| {
            let state = open_state.clone();
            let host = on_picker
                .clone()
                .map(|handler| handler.map(move |open| (picker, open)));
            EventHandler::new(move |open: bool, window: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| {
                    if open {
                        state.picker = Some(picker);
                    } else if state.picker == Some(picker) {
                        state.picker = None;
                    }
                    cx.notify();
                });
                if let Some(host) = &host {
                    host.emit(open, window, cx);
                }
            })
        };
        let button = |name: &'static str, icon| {
            let label = lang.text(name);
            Button::new(key.button_id(name))
                .xsmall()
                .ghost()
                .disabled(!editable)
                .w(px(24.))
                .px_0()
                .accessibility_label(label.clone())
                .tooltip(label)
                .child(glyph(icon, 14., p.muted))
        };
        let priority_open = controlled.then(|| is_open(RowPicker::Priority));
        let priority_visibility = Some(open_change(RowPicker::Priority));
        let priority_slot = div()
            .w(PRIORITY_WIDTH)
            .flex_shrink_0()
            .flex()
            .items_center()
            .when_some(priority, |el, priority| {
                el.child(PriorityChip {
                    priority,
                    key,
                    enabled: editable,
                    locale: lang,
                    palette: p,
                    on_change: edit.clone(),
                    open: priority_open,
                    on_open_change: priority_visibility.clone(),
                })
            })
            .when(priority.is_none(), |el| {
                el.debug_selector(move || format!("{prefix}task-priority-slot"))
                    .child(PriorityGhostChip {
                        group: group.clone(),
                        key,
                        // An overlay cluster is hidden at rest as a whole, so its ghost stays
                        // visible whenever the cluster shows, including keyboard focus.
                        selected: selected || overlay,
                        enabled: editable,
                        locale: lang,
                        palette: p,
                        on_change: edit.clone(),
                        open: priority_open,
                        on_open_change: priority_visibility,
                    })
            });
        let actions = div()
            .id(key.button_id("row-actions"))
            .track_focus(&focus)
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(2.))
            .mt(Tokens::SPACE_2)
            .on_click(|_, _, cx| cx.stop_propagation());
        let actions = if overlay {
            actions
                .absolute()
                .top_0()
                .right_0()
                .px(px(4.))
                .rounded(Tokens::RADIUS_MD)
                .bg(rgb(p.canvas))
                .group_hover(group.clone(), |style| style.bg(rgb(p.hover)))
                .when(!revealed, |el| el.opacity(0.))
        } else {
            actions
        };
        let dates_hidden = if overlay {
            !revealed
        } else {
            !focus_inside && !picker_open
        };
        actions
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .when(dates_hidden, |el| {
                        let el = el.opacity(0.);
                        if overlay {
                            el
                        } else {
                            el.group_hover(group.clone(), |style| style.opacity(1.))
                        }
                    })
                    .children(
                        [
                            (PlanningKind::Scheduled, "scheduled", "icons/calendar.svg"),
                            (PlanningKind::Deadline, "deadline", "icons/clock.svg"),
                        ]
                        .map(|(kind, name, icon)| {
                            let date_picker = match kind {
                                PlanningKind::Scheduled => RowPicker::Scheduled,
                                PlanningKind::Deadline => RowPicker::Deadline,
                            };
                            div()
                                .debug_selector(move || format!("{prefix}row-action-{name}"))
                                .child(
                                    PlanningMenu {
                                        id: key.element_id(match kind {
                                            PlanningKind::Scheduled => "scheduled-date-picker",
                                            PlanningKind::Deadline => "deadline-date-picker",
                                        }),
                                        kind,
                                        current: task.date(kind),
                                        today,
                                        locale: lang,
                                        palette: p,
                                        on_change: edit
                                            .clone()
                                            .map(move |day| TaskAction::Planning(kind, day)),
                                        open: controlled.then(|| is_open(date_picker)),
                                        open_calendar: open_picker
                                            .is_some_and(|p| p.picker == date_picker && p.calendar),
                                        on_open_change: Some(open_change(date_picker)),
                                    }
                                    .attach(
                                        button(name, icon),
                                        DateAnchor::Icon,
                                        window,
                                        cx,
                                    ),
                                )
                        }),
                    ),
            )
            .child(priority_slot)
            .when_some(on_edit, |el, on_edit| {
                let edit_label = lang.text("edit-task");
                el.child(
                    div()
                        .debug_selector(move || format!("{prefix}row-action-edit"))
                        .child(
                            Button::new(key.button_id("edit"))
                                .xsmall()
                                .ghost()
                                .disabled(!editable)
                                .w(px(24.))
                                .px_0()
                                .accessibility_label(edit_label.clone())
                                .tooltip(edit_label)
                                .child(
                                    gpui::svg()
                                        .path("icons/pencil.svg")
                                        .size(px(14.))
                                        .flex_shrink_0()
                                        .text_color(gpui::rgb(p.faint))
                                        .group_hover(group, |style| {
                                            style.text_color(gpui::rgb(p.muted))
                                        }),
                                )
                                .on_click(on_edit.stopping_listener(())),
                        ),
                )
            })
            .when(overlay && !revealed, |el| {
                el.child(
                    div()
                        .debug_selector(move || format!("{prefix}row-actions-shield"))
                        .absolute()
                        .inset(px(0.))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            if let Some(handler) = &shield_click {
                                handler.emit((), window, cx);
                            }
                        }),
                )
            })
    }
}
