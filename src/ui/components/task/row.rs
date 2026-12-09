use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, Pixels, RenderOnce,
    SharedString, Window, div, prelude::*, px,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::tasks::Task;

use super::TaskAction;
use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront, STEP};
use super::children::{ChildPreview, PreviewLine};
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::meta::TaskMeta;
use super::open::OpenTask;
use super::priority::{PriorityChip, PriorityGhostChip};
use super::title::TaskTitle;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::motion::LEAVE_ANIMATION;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::ease_out;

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
}

/// One task in a list: a bullet holding the completion circle, the status pill, the priority flag,
/// the title with its metadata, and the notes nested under it as bullets of their own.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskRow {
    pub index: usize,
    pub task: Task,
    pub motion: Option<RowMotion>,
    pub editable: bool,
    pub selected: bool,
    pub compact: bool,
    pub depth: usize,
    pub progress: Option<(usize, usize)>,
    pub expanded: Option<bool>,
    /// The notes and nested tasks this row previews under its title.
    pub preview: Vec<PreviewLine>,
    pub locale: Locale,
    pub today: NaiveDate,
    pub activity_time: Option<i64>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskRowEvent>,
}

impl RenderOnce for TaskRow {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let task = &self.task;
        let before = self.motion.map(|motion| motion.before);
        let activate = self.on_event.map(TaskRowEvent::Activate);
        let selected = self.selected;
        let title = if task.title_text().is_empty() {
            self.locale.text("untitled-task")
        } else {
            task.title.clone()
        };
        let preview = self.preview;
        let has_preview = !preview.is_empty();
        let narrow = window.viewport_size().width < Tokens::NARROW_VIEWPORT_WIDTH;
        let max_indent = if narrow { 3 } else { 8 };
        let priority = task.priority();
        // The priority slot is always there (a flag, or its hidden ghost), so titles and metadata
        // start at the same edge whether or not the task has a priority.
        let gutter = Tokens::ROW_PRIORITY_GUTTER;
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
        let has_meta = scheduled.is_some()
            || deadline.is_some()
            || repeat.is_some()
            || self.progress.is_some_and(|(_, total)| total > 0)
            || self.activity_time.is_some();
        let meta = TaskMeta {
            row: self.index,
            progress: self.progress,
            scheduled,
            deadline,
            repeat,
            repeat_token,
            active: task.is_active(),
            activity_time: self.activity_time,
            today: self.today,
            locale: self.locale,
            palette: p,
        };
        let group: SharedString = format!("bullet-{}", self.index).into();
        let body = div()
            .flex_1()
            .min_w_0()
            .relative()
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_2)
            // The pill keeps its own column so titles line up whether or not a task is started.
            .child(div().absolute().left(px(0.)).top(px(0.)).child(StatusPill {
                status: task.status,
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate.clone(),
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Tokens::SPACE_8)
                    .pl(px(48.))
                    .when_some(priority, |el, priority| {
                        el.child(PriorityChip {
                            priority,
                            key: self.index,
                            enabled: self.editable,
                            locale: self.locale,
                            palette: p,
                            on_change: self.on_event.map(TaskRowEvent::Edit),
                        })
                    })
                    .when(priority.is_none(), |el| {
                        el.child(div().debug_selector(|| "task-priority-slot".into()).child(
                            PriorityGhostChip {
                                group: group.clone(),
                                key: self.index,
                                selected,
                                enabled: self.editable,
                                locale: self.locale,
                                palette: p,
                                on_change: self.on_event.map(TaskRowEvent::Edit),
                            },
                        ))
                    })
                    .child(TaskTitle {
                        id: ElementId::named_usize("task-title", self.index),
                        text: title,
                        active: task.is_active(),
                        done: task.status == TaskMarker::Done,
                        palette: p,
                    }),
            )
            .when(!task.directives().is_empty(), |el| {
                el.child(div().ml(gutter).child(BlockText {
                    name: "task-row-directives".into(),
                    text: task.directives().to_owned(),
                    clamp_prose: false,
                    locale: self.locale,
                    palette: p,
                }))
            })
            .when(has_meta, |el| {
                el.child(
                    div()
                        .ml(gutter)
                        .debug_selector(|| "task-metadata".into())
                        .child(meta),
                )
            });
        let row = div()
            .id(("task", self.index))
            .debug_selector(move || format!("task-row-{}", self.index))
            .ml(px(self.depth.min(max_indent) as f32 * STEP))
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
            })
            .when(self.expanded != Some(false) && has_preview, move |el| {
                el.child(ChildPreview {
                    row: self.index,
                    lines: preview,
                    compact: self.compact,
                    locale: self.locale,
                    palette: p,
                    on_open: self.on_event.map(|()| TaskRowEvent::Select),
                })
            });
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
