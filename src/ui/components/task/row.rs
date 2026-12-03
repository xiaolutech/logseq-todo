use chrono::NaiveDate;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, IntoElement, Pixels, RenderOnce, Window, div,
    prelude::*, px, rgb,
};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::tasks::Task;

use super::TaskAction;
use super::children::ChildPreview;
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
    ToggleSubtasks,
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
        let meta = TaskMeta {
            progress: self.progress,
            page: self.page,
            scheduled: task.date(PlanningKind::Scheduled),
            deadline: task.date(PlanningKind::Deadline),
            active: task.is_active(),
            activity_time: self.activity_time,
            today: self.today,
            locale: self.locale,
            palette: p,
        };
        let mut meta = Some(meta);
        let body = div()
            .id("edit-task")
            .flex_1()
            .cursor_pointer()
            .on_click(self.on_event.listener(TaskRowEvent::Select))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .min_w_0()
                    .when_some(task.priority(), |el, priority| {
                        el.child(PriorityChip {
                            priority,
                            enabled: self.editable,
                            locale: self.locale,
                            palette: p,
                            on_change: self.on_event.map(TaskRowEvent::Edit),
                        })
                    })
                    .child(div().flex_1().min_w_0().child(TaskTitle {
                        text: title,
                        active: task.is_active(),
                        done: task.status == TaskMarker::Done,
                        palette: p,
                    }))
                    .when(self.depth > max_indent, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(p.muted))
                                .child(self.locale.count("task-level", self.depth + 1)),
                        )
                    }),
            )
            .when(!children.is_empty(), |el| {
                el.child(ChildPreview {
                    children: children.to_vec(),
                    compact: self.compact,
                    locale: self.locale,
                    palette: p,
                })
            })
            .when(self.depth == 0 && !task.ancestors().is_empty(), |el| {
                el.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(format!("↳ {}", task.ancestors().join(" › "))),
                )
            })
            .when(narrow, |el| el.child(meta.take().unwrap()));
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
            .gap(px(6.))
            .px(px(4.))
            .py(px(if self.compact { 6. } else { 9. }))
            .border_b_1()
            .border_color(rgb(p.line))
            .rounded(px(8.))
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .child(
                div()
                    .w(px(24.))
                    .flex_shrink_0()
                    .when_some(self.expanded, |el, expanded| {
                        let label = self.locale.text(if expanded {
                            "collapse-subtasks"
                        } else {
                            "expand-subtasks"
                        });
                        el.child(
                            Button::new("toggle-subtasks")
                                .debug_selector(|| "toggle-subtasks".into())
                                .ghost()
                                .small()
                                .icon(Icon::empty().path(if expanded {
                                    "icons/chevron-down.svg"
                                } else {
                                    "icons/chevron-right.svg"
                                }))
                                .tooltip(label.clone())
                                .accessibility_label(label)
                                .on_click(
                                    self.on_event
                                        .stopping_listener(TaskRowEvent::ToggleSubtasks),
                                ),
                        )
                    }),
            )
            .child(StatusCircle {
                status: task.status,
                priority: task.priority(),
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate.clone(),
            })
            .child(StatusPill {
                status: task.status,
                before,
                enabled: self.editable,
                palette: p,
                on_change: activate,
            })
            .child(body)
            .when_some(meta, |el, meta| {
                el.child(
                    div()
                        .id("task-metadata")
                        .debug_selector(|| "task-metadata".into())
                        .max_w(px(240.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .on_click(self.on_event.listener(TaskRowEvent::Select))
                        .child(meta),
                )
            })
            .child(OpenTask {
                locale: self.locale,
                palette: p,
                on_open: self.on_event.map(|()| TaskRowEvent::Select),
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
