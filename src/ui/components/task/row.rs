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

use super::actions::{RowActions, RowActionsReveal};
use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront, STEP};
use super::children::ChildPreview;
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::menu::{RowMenu, row_context_menu, status_menu};
use super::meta::{TaskMeta, TaskProgress};
use super::open::OpenTask;
use super::title::TaskTitle;
use super::{PickerKey, RowPicker, RowPickerOpen, TaskAction};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::motion::LEAVE_ANIMATION;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::ease_out;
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
                        el.child(RowActions {
                            key: PickerKey::Row(self.index),
                            group: group.clone(),
                            debug_prefix: "",
                            reveal: RowActionsReveal::Inline,
                            task: task.clone(),
                            selected: self.selected,
                            editable: self.editable,
                            today: self.today,
                            locale: self.locale,
                            palette: p,
                            picker: self.picker,
                            on_picker: Some(
                                self.on_event
                                    .map(|(picker, open)| TaskRowEvent::Picker(picker, open)),
                            ),
                            on_change: self.on_event.map(TaskRowEvent::Edit),
                            on_edit: Some(self.on_event.map(|()| TaskRowEvent::Select)),
                            hovered: false,
                            on_shield_click: None,
                        })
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
