use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, IntoElement, Pixels, RenderOnce, Window, div,
    prelude::*, px, rgb,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::tasks::Task;

use super::TaskAction;
use super::children::ChildPreview;
use super::marker::{StatusCircle, StatusPill};
use super::meta::TaskMeta;
use super::priority::PriorityChip;
use super::title::TaskTitle;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::motion::LEAVE_ANIMATION;
use crate::ui::theme::{Palette, mixed_color};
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
    /// The circle or status pill was clicked; focus returns to the list.
    Activate(TaskAction),
    /// A row menu chose an edit.
    Edit(TaskAction),
}

/// One task in a list, Logseq-style: circle, marker and priority inline before the title, then
/// nested bullets and a metadata line.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskRow {
    pub index: usize,
    pub task: Task,
    pub motion: Option<RowMotion>,
    pub editable: bool,
    pub selected: bool,
    pub compact: bool,
    pub locale: Locale,
    pub today: NaiveDate,
    /// The page or journal label, when the view groups tasks by something else.
    pub page: Option<String>,
    pub activity_time: Option<i64>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskRowEvent>,
}

impl RenderOnce for TaskRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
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
        let children = task.children();
        let body = div()
            .id("edit-task")
            .flex_1()
            .cursor_pointer()
            .on_click(self.on_event.listener(TaskRowEvent::Select))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(TaskTitle {
                text: title,
                active: task.is_active(),
                done: task.status == TaskMarker::Done,
                palette: p,
            })
            .when(!children.is_empty(), |el| {
                el.child(ChildPreview {
                    children: children.to_vec(),
                    compact: self.compact,
                    locale: self.locale,
                    palette: p,
                })
            })
            .child(TaskMeta {
                page: self.page,
                scheduled: task.date(PlanningKind::Scheduled),
                deadline: task.date(PlanningKind::Deadline),
                active: task.is_active(),
                ancestors: task.ancestors().to_vec(),
                block: task.block_position(),
                activity_time: self.activity_time,
                today: self.today,
                locale: self.locale,
                palette: p,
            });
        let row = div()
            .id(("task", self.index))
            .relative()
            .flex()
            .items_start()
            .gap(px(9.))
            .px_3()
            .py(px(if self.compact { 7. } else { 14. }))
            .border_b_1()
            .border_color(rgb(mixed_color(p.canvas, p.line, 0.55)))
            .rounded(px(5.))
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .child(StatusCircle {
                status: task.status,
                priority: task.priority(),
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate.clone(),
            })
            .child(
                // A fixed slot keeps the titles of every row on one line, whatever the marker and
                // priority are; the long IN-PROGRESS marker is the one that may widen it.
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w(px(88.))
                    .flex_shrink_0()
                    .child(StatusPill {
                        status: task.status,
                        before,
                        enabled: self.editable,
                        palette: p,
                        on_change: activate,
                    })
                    .when_some(task.priority(), |el, priority| {
                        el.child(PriorityChip {
                            priority,
                            enabled: self.editable,
                            locale: self.locale,
                            palette: p,
                            on_change: self.on_event.map(TaskRowEvent::Edit),
                        })
                    }),
            )
            .child(body)
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(6.))
                        .bottom(px(6.))
                        .w(px(2.))
                        .rounded(px(1.))
                        .bg(rgb(p.blue)),
                )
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
