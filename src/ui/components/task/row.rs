use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, MouseButton,
    MouseDownEvent, Pixels, RenderOnce, SharedString, Window, div, prelude::*, px,
};
use gpui_component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    menu::ContextMenuExt as _,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::tasks::{DateKind, Task, View};

use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront, STEP};
use super::children::ChildPreview;
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::menu::{RowMenu, row_context_menu, status_menu};
use super::meta::{TaskMeta, TaskProgress};
use super::open::OpenTask;
use super::planning::{DateAnchor, PlanningMenu};
use super::priority::{PRIORITY_WIDTH, PriorityChip, PriorityGhostChip};
use super::title::TaskTitle;
use super::{RowPicker, RowPickerOpen, TaskAction};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::motion::LEAVE_ANIMATION;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::{ease_out, glyph};
use crate::ui::workflow::StatusOptions;

/// A status change the row animates: from `before`, optionally collapsing a row that leaves.
#[derive(Clone, Copy)]
pub(in crate::ui) struct RowMotion {
    pub before: TaskMarker,
    pub collapsing: bool,
    pub height: Option<Pixels>,
}

#[derive(Clone, Copy)]
pub(in crate::ui) enum TaskRowEvent {
    /// The row body was clicked to open the task's details.
    Select,
    ExpandSubtasks(bool),
    /// The circle or status pill was clicked; focus returns to the list.
    Activate(TaskAction),
    /// A row menu chose an edit.
    Edit(TaskAction),
    /// A row picker opened or closed, from a shortcut, the context menu or its trigger.
    Picker(RowPicker, bool),
    /// Open a date picker directly in its calendar (the context menu's “Pick date…”).
    PickDate(RowPicker),
    /// The row was right-clicked to select it without opening its details.
    Focus,
    /// Open the task's source block in Logseq.
    OpenInLogseq,
}

/// One task in a list: a bullet holding the completion circle, the status pill, the priority flag,
/// the title with its metadata, and the notes nested under it as bullets of their own.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskRow {
    pub index: usize,
    pub task: Task,
    pub motion: Option<RowMotion>,
    pub editable: bool,
    pub status_options: StatusOptions,
    pub selected: bool,
    /// The picker a shortcut or the context menu asked this row to draw open.
    pub picker: Option<RowPickerOpen>,
    pub compact: bool,
    /// The list column is narrow enough that deep indentation would squeeze the title.
    pub narrow: bool,
    pub depth: usize,
    pub progress: Option<(usize, usize)>,
    pub expanded: Option<bool>,
    /// The notes and nested tasks this row previews under its title.
    pub preview: Option<ChildPreview>,
    pub locale: Locale,
    pub today: NaiveDate,
    pub due_soon_days: i64,
    pub view: View,
    pub view_date: Option<(NaiveDate, DateKind)>,
    pub activity_time: Option<i64>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskRowEvent>,
}

impl RenderOnce for TaskRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let task = &self.task;
        let before = self.motion.map(|motion| motion.before);
        let activate = self.on_event.map(TaskRowEvent::Activate);
        let selected = self.selected;
        let open_picker = self.picker;
        let is_open = move |kind: RowPicker| open_picker.is_some_and(|p| p.picker == kind);
        let status_options = self.status_options;
        let today = self.today;
        let locale = self.locale;
        let editable = self.editable;
        let status = task.status;
        let status_label = format!("{} {}", self.locale.text("status"), status.as_str());
        let status_day = task.date(PlanningKind::Scheduled);
        let deadline_day = task.date(PlanningKind::Deadline);
        let title = if task.title_text().is_empty() {
            self.locale.text("untitled-task")
        } else {
            task.title.clone()
        };
        let max_indent = if self.narrow { 3 } else { 8 };
        let priority = task.priority();
        // A row without dates, progress or an activity stamp keeps one line: the metadata strip is
        // omitted instead of leaving an empty band under every task.
        let scheduled = task.planned(PlanningKind::Scheduled);
        let deadline = task.planned(PlanningKind::Deadline);
        // The planned field decides when the task comes back, so its repeat is the one shown; a
        // task repeating on its deadline alone still reads as repeating.
        let repeat = scheduled
            .as_ref()
            .and_then(|planned| planned.repeat)
            .or_else(|| deadline.as_ref().and_then(|planned| planned.repeat));
        // The token, not the re-spelling: a `+1m/3d` stamp keeps its warning in the hover text.
        let repeat_token = [PlanningKind::Scheduled, PlanningKind::Deadline]
            .into_iter()
            .find_map(|kind| task.repeater(kind).map(str::to_owned));
        let progress = self.progress.filter(|(_, total)| *total > 0);
        let has_meta = scheduled.is_some()
            || deadline.is_some()
            || self.view_date.is_some()
            || repeat.is_some()
            || self.activity_time.is_some();
        let meta = TaskMeta {
            row: self.index,
            scheduled,
            deadline,
            view: self.view,
            view_date: self.view_date,
            repeat,
            repeat_token,
            active: task.is_active(),
            activity_time: self.activity_time,
            today: self.today,
            due_soon_days: self.due_soon_days,
            locale: self.locale,
            palette: p,
            on_change: self.editable.then(|| self.on_event.map(TaskRowEvent::Edit)),
        };
        let group: SharedString = format!("bullet-{}", self.index).into();
        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_2)
            .child(TaskTitle {
                id: ElementId::named_usize("task-title", self.index),
                text: title,
                status: task.status,
                palette: p,
            })
            .when(!task.directives().is_empty(), |el| {
                el.child(BlockText {
                    name: "task-row-directives".into(),
                    text: task.directives().to_owned(),
                    clamp_prose: false,
                    locale: self.locale,
                    palette: p,
                })
            });
        // Progress sits under the status pill on the metadata line, so both columns share a row.
        let meta_line = (has_meta || progress.is_some()).then(|| {
            div()
                .flex()
                .items_start()
                .gap(Tokens::SPACE_8)
                .child(
                    div()
                        .w(StatusPill::width(window))
                        .flex_shrink_0()
                        .when_some(progress, |el, (done, total)| {
                            el.child(TaskProgress {
                                done,
                                total,
                                palette: p,
                            })
                        }),
                )
                .child(div().flex_1().min_w_0().when(has_meta, |el| {
                    el.debug_selector(|| "task-metadata".into()).child(meta)
                }))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_2)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Tokens::SPACE_8)
                    .child(
                        div().mt(Tokens::SPACE_4).flex_shrink_0().child(status_menu(
                            status,
                            Button::new("row-status-trigger")
                                .xsmall()
                                .custom(ButtonCustomVariant::new(cx))
                                .w(StatusPill::width(window))
                                .h(px(17.))
                                .px_0()
                                .accessibility_label(status_label)
                                .child(StatusPill {
                                    status,
                                    before,
                                    next: status_options
                                        .workflow
                                        .toggle(status)
                                        .filter(|_| editable),
                                    palette: p,
                                    on_change: activate.clone(),
                                })
                                .disabled(!self.editable),
                            self.index,
                            status_options,
                            p,
                            &self.on_event.map(TaskRowEvent::Edit),
                            Some(is_open(RowPicker::Status)),
                            Some(
                                self.on_event
                                    .map(|open| TaskRowEvent::Picker(RowPicker::Status, open)),
                            ),
                            // A left click keeps the pill's quick toggle; the full menu is on `s`,
                            // the context menu, and (harmlessly) a middle click.
                            MouseButton::Middle,
                            window,
                            cx,
                        )),
                    )
                    .child(content)
                    .when(self.editable, |el| {
                        el.child(self.hover_actions(group.clone(), window, cx))
                    }),
            )
            .children(meta_line);
        let own_row = div()
            .id(("task-own-row", self.index))
            .debug_selector(move || format!("task-own-row-{}", self.index))
            .flex()
            .flex_col()
            .child(Bullet {
                id: ElementId::Name(format!("task-bullet-{}", self.index).into()),
                debug: format!("task-bullet-{}", self.index),
                depth: 0,
                group: group.clone(),
                padding: if self.compact { 3. } else { 5. },
                selected,
                palette: p,
                front: BulletFront {
                    group,
                    open: Some(
                        OpenTask {
                            locale: self.locale,
                            palette: p,
                            dots: true,
                            on_open: self.on_event.map(|()| TaskRowEvent::Select),
                        }
                        .into_any_element(),
                    ),
                    fold: self.expanded.map(|expanded| {
                        FoldToggle {
                            id: "toggle-subtasks",
                            expanded,
                            enabled: true,
                            compact: true,
                            locale: self.locale,
                            on_change: self.on_event.map(TaskRowEvent::ExpandSubtasks),
                        }
                        .into_any_element()
                    }),
                },
                marker: StatusCircle {
                    status: task.status,
                    priority,
                    before,
                    enabled: self.editable,
                    palette: p,
                    on_change: activate.clone(),
                }
                .into_any_element(),
                body: body.into_any_element(),
                on_click: Some(self.on_event.map(|()| TaskRowEvent::Select)),
            });
        let focus_row = self.on_event.map(|()| TaskRowEvent::Focus);
        let own_row = own_row.capture_any_mouse_down(move |event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Right {
                focus_row.emit((), window, cx);
            }
        });
        let menu_event = self.on_event.clone();
        let menu = own_row.context_menu(move |menu, window, cx| {
            row_context_menu(
                RowMenu {
                    status,
                    status_options,
                    priority,
                    scheduled: status_day,
                    deadline: deadline_day,
                    today,
                    locale,
                    editable,
                    on_event: menu_event.clone(),
                },
                menu,
                window,
                cx,
            )
        });
        // The context menu belongs to the row's own body, not the nested preview bullets below
        // it: right-clicking a preview line must not act on the parent task.
        let row = div()
            .id(("task", self.index))
            .debug_selector(move || format!("task-row-{}", self.index))
            .ml(px(self.depth.min(max_indent) as f32 * STEP))
            .flex()
            .flex_col()
            .child(menu)
            .children(self.preview.filter(|_| self.expanded != Some(false)));
        collapse(row.into_any_element(), self.motion, self.compact)
    }
}

impl TaskRow {
    fn hover_actions(
        &self,
        group: SharedString,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let lang = self.locale;
        let priority = self.task.priority();
        let open_picker = self.picker;
        let is_open = move |kind: RowPicker| open_picker.is_some_and(|p| p.picker == kind);
        let opens_calendar =
            move |kind: RowPicker| open_picker.is_some_and(|p| p.picker == kind && p.calendar);
        let edit = self.on_event.map(TaskRowEvent::Edit);
        let select = self.on_event.map(|()| TaskRowEvent::Select);
        let focus = window.use_keyed_state(("row-actions-focus", self.index), cx, |_, cx| {
            cx.focus_handle()
        });
        let focus = focus.read(cx);
        let button = |key, icon| {
            let label = lang.text(key);
            Button::new(key)
                .xsmall()
                .ghost()
                .w(px(24.))
                .px_0()
                .accessibility_label(label.clone())
                .tooltip(label)
                .child(glyph(icon, 14., p.muted))
        };
        let priority_open = Some(is_open(RowPicker::Priority));
        let priority_visibility = Some(
            self.on_event
                .map(|open| TaskRowEvent::Picker(RowPicker::Priority, open)),
        );
        let priority_slot = div()
            .w(PRIORITY_WIDTH)
            .flex_shrink_0()
            .flex()
            .items_center()
            .when_some(priority, |el, priority| {
                el.child(PriorityChip {
                    priority,
                    key: self.index,
                    enabled: self.editable,
                    locale: lang,
                    palette: p,
                    on_change: edit.clone(),
                    open: priority_open,
                    on_open_change: priority_visibility.clone(),
                })
            })
            .when(priority.is_none(), |el| {
                el.debug_selector(|| "task-priority-slot".into())
                    .child(PriorityGhostChip {
                        group: group.clone(),
                        key: self.index,
                        selected: self.selected,
                        enabled: self.editable,
                        locale: lang,
                        palette: p,
                        on_change: edit.clone(),
                        open: priority_open,
                        on_open_change: priority_visibility,
                    })
            });
        let edit_label = lang.text("edit-task");
        div()
            .id("row-actions")
            .track_focus(focus)
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(px(2.))
            .mt(Tokens::SPACE_2)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .when(
                        !focus.contains_focused(window, cx) && self.picker.is_none(),
                        |el| {
                            el.opacity(0.)
                                .group_hover(group.clone(), |style| style.opacity(1.))
                        },
                    )
                    .children(
                        [
                            (PlanningKind::Scheduled, "scheduled", "icons/calendar.svg"),
                            (PlanningKind::Deadline, "deadline", "icons/clock.svg"),
                        ]
                        .map(|(kind, key, icon)| {
                            let date_picker = match kind {
                                PlanningKind::Scheduled => RowPicker::Scheduled,
                                PlanningKind::Deadline => RowPicker::Deadline,
                            };
                            div()
                                .debug_selector(move || format!("row-action-{key}"))
                                .child(
                                    PlanningMenu {
                                        id: (key, self.index).into(),
                                        kind,
                                        current: self.task.date(kind),
                                        today: self.today,
                                        locale: lang,
                                        palette: p,
                                        on_change: edit
                                            .clone()
                                            .map(move |day| TaskAction::Planning(kind, day)),
                                        open: Some(is_open(date_picker)),
                                        open_calendar: opens_calendar(date_picker),
                                        on_open_change: Some(self.on_event.map(move |open| {
                                            TaskRowEvent::Picker(date_picker, open)
                                        })),
                                    }
                                    .attach(
                                        button(key, icon),
                                        DateAnchor::Icon,
                                        window,
                                        cx,
                                    ),
                                )
                        }),
                    ),
            )
            .child(priority_slot)
            .child(
                div().debug_selector(|| "row-action-edit".into()).child(
                    Button::new("edit")
                        .xsmall()
                        .ghost()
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
                                .group_hover(group, |style| style.text_color(gpui::rgb(p.muted))),
                        )
                        .on_click(select.stopping_listener(())),
                ),
            )
    }
}

/// Shrinks a leaving row to nothing so the rows below slide up instead of jumping.
fn collapse(row: AnyElement, motion: Option<RowMotion>, compact: bool) -> AnyElement {
    let Some(motion) = motion.filter(|motion| motion.collapsing) else {
        return row;
    };
    let height = motion.height.unwrap_or(px(if compact { 58. } else { 70. }));
    div()
        .overflow_hidden()
        .child(row)
        .with_animation(
            "leave",
            Animation::new(LEAVE_ANIMATION).with_easing(ease_out),
            move |el, delta| el.h(height * (1. - delta)).opacity(1. - delta),
        )
        .into_any_element()
}
