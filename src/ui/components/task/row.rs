use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, Pixels, RenderOnce,
    Window, div, prelude::*, px, rgb,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::tasks::Task;

use super::TaskAction;
use super::children::ChildPreview;
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::meta::TaskMeta;
use super::open::OpenTask;
use super::priority::PriorityChip;
use super::title::TaskTitle;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::motion::LEAVE_ANIMATION;
use crate::ui::theme::Palette;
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

/// One task in a list: fold slot, completion circle, title with its metadata, and a right column
/// holding the priority flag. Nested bullets stay under the title.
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
    pub locale: Locale,
    pub today: NaiveDate,
    /// The page or journal label, when the view groups tasks by something else.
    pub page: Option<String>,
    pub activity_time: Option<i64>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskRowEvent>,
}

impl RenderOnce for TaskRow {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        // The group header names the page; the row no longer repeats it. Keep the field for the
        // caller's construction contract.
        let _ = &self.page;
        let task = &self.task;
        let before = self.motion.map(|motion| motion.before);
        let activate = self.on_event.map(TaskRowEvent::Activate);
        let selected = self.selected;
        let title = if task.title_text().is_empty() {
            self.locale.text("untitled-task")
        } else {
            task.title.clone()
        };
        let children = task.children();
        let narrow = window.viewport_size().width < px(1040.);
        let max_indent = if narrow { 3 } else { 8 };
        // A row without ancestors, dates, progress or an activity stamp keeps one line: the
        // metadata strip is omitted instead of leaving an empty 16px band under every task.
        let has_meta = !task.ancestors().is_empty()
            || task.date(PlanningKind::Scheduled).is_some()
            || task.date(PlanningKind::Deadline).is_some()
            || self.progress.is_some_and(|(_, total)| total > 0)
            || self.activity_time.is_some();
        let meta = TaskMeta {
            progress: self.progress,
            ancestors: task.ancestors().to_vec(),
            scheduled: task.date(PlanningKind::Scheduled),
            deadline: task.date(PlanningKind::Deadline),
            active: task.is_active(),
            activity_time: self.activity_time,
            today: self.today,
            locale: self.locale,
            palette: p,
        };
        let body = div()
            .id("edit-task")
            .flex_1()
            .cursor_pointer()
            .on_click(self.on_event.listener(TaskRowEvent::Select))
            .min_w_0()
            .relative()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().absolute().left(px(0.)).top(px(0.)).child(StatusPill {
                status: task.status,
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate.clone(),
            }))
            .child(TaskTitle {
                id: ElementId::named_usize("task-title", self.index),
                text: title,
                active: task.is_active(),
                done: task.status == TaskMarker::Done,
                palette: p,
            })
            .when(has_meta, |el| {
                el.child(
                    div()
                        .id("task-metadata")
                        .debug_selector(|| "task-metadata".into())
                        .on_click(self.on_event.listener(TaskRowEvent::Select))
                        .child(meta),
                )
            })
            .when(self.expanded != Some(false) && !children.is_empty(), |el| {
                el.child(ChildPreview {
                    children: children.to_vec(),
                    compact: self.compact,
                    locale: self.locale,
                    palette: p,
                })
            });
        let row = div()
            .id(("task", self.index))
            .debug_selector(move || format!("task-row-{}", self.index))
            .relative()
            .ml(px(self.depth.min(max_indent) as f32 * 18.))
            .when(self.depth > 0, |el| {
                el.border_l_1().border_color(rgb(p.line))
            })
            .flex()
            .items_start()
            .gap(px(10.))
            .rounded(px(8.))
            .px(px(12.))
            .py(px(if self.compact { 3. } else { 6. }))
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .child(
                div()
                    .w(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(OpenTask {
                        locale: self.locale,
                        palette: p,
                        dot: true,
                        on_open: self.on_event.map(|()| TaskRowEvent::Select),
                    })
                    .child(div().w(px(12.)).flex_shrink_0().when_some(
                        self.expanded,
                        |el, expanded| {
                            el.child(FoldToggle {
                                id: "toggle-subtasks",
                                expanded,
                                enabled: true,
                                locale: self.locale,
                                on_change: self.on_event.map(TaskRowEvent::ExpandSubtasks),
                            })
                        },
                    )),
            )
            .child(StatusCircle {
                status: task.status,
                priority: task.priority(),
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate.clone(),
            })
            .child(body)
            .child(
                div()
                    .debug_selector(|| "task-right-column".into())
                    .w(px(30.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(2.))
                    .when_some(task.priority(), |el, priority| {
                        el.child(PriorityChip {
                            priority,
                            enabled: self.editable,
                            locale: self.locale,
                            palette: p,
                            on_change: self.on_event.map(TaskRowEvent::Edit),
                        })
                    }),
            );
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
