use chrono::{DateTime, Local, NaiveDate};
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, Stateful, StyledText, div,
    prelude::*, px, rgb,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Change, Task, View, deadline_soon, status_group};

use super::super::{LEAVE_ANIMATION, STATUS_ANIMATION, StatusMotion, TodoApp, work_status};
use super::highlight::title_highlights;
use super::theme::{Palette, mix, mixed_color};
use super::widgets::{ease_out, glyph};

impl TodoApp {
    pub(super) fn task_row(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let task = &self.tasks[index];
        let motion = self
            .motion
            .as_ref()
            .filter(|motion| motion.before.same_position(task));
        let can_edit = !self.busy() && !self.motion.as_ref().is_some_and(|motion| motion.leaving);
        let selected = self
            .selected
            .as_ref()
            .is_some_and(|selected| selected == task.id());
        let circle = self.status_circle(index, motion, can_edit, p, cx);
        let pill = self.status_pill(index, motion, can_edit, p, cx);
        let priority = task.priority();
        let row = div()
            .id(("task", index))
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
            .child(circle)
            .child(pill)
            .when_some(priority, |el, priority| {
                el.child(self.priority_control(index, priority, can_edit, p, cx))
            })
            .child(self.edit_area(index, p, cx));
        if let Some(motion) = motion.filter(|motion| motion.collapsing) {
            let height = motion
                .height
                .unwrap_or(px(if self.compact { 58. } else { 70. }));
            div()
                .overflow_hidden()
                .child(row)
                .with_animation(
                    "leave",
                    Animation::new(LEAVE_ANIMATION).with_easing(ease_out),
                    move |el, delta| el.h(height * (1. - delta)).opacity(1. - delta),
                )
                .into_any_element()
        } else {
            row.into_any_element()
        }
    }

    fn status_circle(
        &self,
        index: usize,
        motion: Option<&StatusMotion>,
        can_edit: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = &self.tasks[index];
        let done = task.status == TaskMarker::Done;
        let circle = div()
            .id("complete")
            .size(px(18.))
            .mt(px(3.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .text_xs()
            .text_color(rgb(p.canvas))
            .when(can_edit, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(move |app, _, window, cx| {
                        cx.stop_propagation();
                        app.focus.focus(window, cx);
                        app.update_graph(Some((index, Change::Complete)), cx);
                    }))
            });
        let ring = task
            .priority()
            .map_or(mixed_color(p.canvas, p.muted, 0.5), |priority| {
                p.priority(priority)
            });
        let checked = p.green;
        let check = |progress: f32| {
            div().w(px(12. * progress)).overflow_hidden().child(glyph(
                "icons/check.svg",
                12.,
                p.canvas,
            ))
        };
        if let Some(motion) = motion {
            let was_done = motion.before.status == TaskMarker::Done;
            circle
                .child(check(0.).with_animation(
                    "check",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        el.w(px(12.
                            * if done {
                                delta
                            } else if was_done {
                                1. - delta
                            } else {
                                0.
                            }))
                    },
                ))
                .with_animation(
                    "ring",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        let amount = if done {
                            delta
                        } else if was_done {
                            1. - delta
                        } else {
                            0.
                        };
                        el.border_color(mix(ring, checked, amount))
                            .bg(gpui::rgba(checked << 8 | (255. * amount) as u32))
                    },
                )
                .into_any_element()
        } else {
            circle
                .border_color(rgb(if done { checked } else { ring }))
                .when(done, |el| el.bg(rgb(checked)).child(check(1.)))
                .into_any_element()
        }
    }

    fn status_pill(
        &self,
        index: usize,
        motion: Option<&StatusMotion>,
        can_edit: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = &self.tasks[index];
        let next = work_status(task.status);
        let pill = div()
            .id("row-status")
            .mt(px(2.))
            .flex_shrink_0()
            .rounded(px(4.))
            .border_1()
            .px(px(6.))
            .line_height(px(18.))
            .text_size(px(10.5))
            .font_family("monospace")
            .font_weight(FontWeight::SEMIBOLD)
            .when(task.status == TaskMarker::Later, |el| el.border_dashed())
            .when(task.status == TaskMarker::Now, |el| {
                el.bg(rgb(mixed_color(p.canvas, p.blue, 0.1)))
            })
            .when(status_group(task.status) == TaskMarker::Canceled, |el| {
                el.line_through()
            })
            .child(task.status.as_str())
            .when_some(next.filter(|_| can_edit), |el, next| {
                el.cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.focus.focus(window, cx);
                        app.update_graph(Some((index, Change::Status(next))), cx);
                    }))
            });
        let tone = p.status(task.status);
        let border = p.pill_border(task.status);
        if let Some(motion) = motion {
            let previous = p.status(motion.before.status);
            let previous_border = p.pill_border(motion.before.status);
            pill.with_animation(
                "pill-tone",
                Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                move |el, delta| {
                    el.border_color(mix(previous_border, border, delta))
                        .text_color(mix(previous, tone, delta))
                },
            )
            .into_any_element()
        } else {
            pill.border_color(rgb(border))
                .text_color(rgb(tone))
                .into_any_element()
        }
    }

    fn priority_control(
        &self,
        index: usize,
        priority: Priority,
        can_edit: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let color = p.priority(priority);
        self.priority_menu(
            index,
            Button::new("row-priority")
                .ghost()
                .mt(px(2.))
                .h(px(20.))
                .px(px(6.))
                .rounded(px(4.))
                .border_color(rgb(mixed_color(p.canvas, color, 0.32)))
                .text_size(px(10.5))
                .font_family("monospace")
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .label(format!("#{}", priority.as_str()))
                .disabled(!can_edit),
            cx,
        )
    }

    fn edit_area(&self, index: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let task = &self.tasks[index];
        let done = task.status == TaskMarker::Done;
        div()
            .id("edit-task")
            .flex_1()
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| {
                app.selected = Some(app.tasks[index].id().clone());
                app.show_editor(index, window, cx);
            }))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(self.title_line(task, done, p))
            .when_some(self.child_preview(task, p), |el, preview| el.child(preview))
            .child(self.meta_line(task, p))
    }

    fn title_line(&self, task: &Task, done: bool, p: Palette) -> Div {
        let title = if task.title_text().is_empty() {
            self.locale.text("untitled-task")
        } else {
            task.title.clone()
        };
        div()
            .min_w_0()
            .text_size(px(15.))
            .line_height(px(24.))
            .when(!task.is_active(), |el| el.text_color(rgb(p.muted)))
            .when(done, |el| el.line_through())
            .child(StyledText::new(title.clone()).with_highlights(title_highlights(&title, p)))
    }

    /// The nested bullets under a task, indented by level and capped so one deep subtree cannot
    /// dominate the list. Nested task blocks are absent from [`Task::children`]: each has its own row.
    fn child_preview(&self, task: &Task, p: Palette) -> Option<Div> {
        /// Deepest subtree shown; the rest is summarized on the last line.
        const MAX: usize = 8;
        let children = task.children();
        if children.is_empty() {
            return None;
        }
        let shown = children.len().min(MAX);
        let hidden = children.len() - shown;
        let (text_size, line_height) = if self.compact {
            (12.0, 18.0)
        } else {
            (12.5, 19.0)
        };
        let lines = children[..shown].iter().map(|child| {
            let indent = (child.level().saturating_sub(1) as f32) * 14.;
            let text = child.text();
            div()
                .pl(px(indent))
                .flex()
                .min_w_0()
                .items_start()
                .gap(px(4.))
                .child(div().flex_shrink_0().child("•"))
                .child(div().flex_1().min_w_0().truncate().child(
                    StyledText::new(text.to_owned()).with_highlights(title_highlights(text, p)),
                ))
        });
        let more = (hidden > 0).then(|| {
            div()
                .pl(px(14.))
                .child(self.locale.count("more-bullets", hidden))
        });
        Some(
            div()
                .debug_selector(|| "task-children".into())
                .ml(px(2.))
                .pl(px(12.))
                .border_l_1()
                .border_color(rgb(p.line))
                .flex()
                .flex_col()
                .text_size(px(text_size))
                .line_height(px(line_height))
                .text_color(rgb(p.faint))
                .children(lines)
                .children(more),
        )
    }

    fn meta_line(&self, task: &Task, p: Palette) -> Div {
        let lang = self.locale;
        let ancestors = task
            .ancestors()
            .iter()
            .map(|title| {
                if title.is_empty() {
                    lang.text("untitled-block")
                } else {
                    title.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" › ");
        let activity_time = self
            .terminal_view()
            .then(|| self.activity.time(task))
            .flatten()
            .and_then(DateTime::from_timestamp_micros)
            .map(|time| {
                let local = time.with_timezone(&Local);
                format!(
                    "{} · {}",
                    lang.task_date(local.date_naive(), self.today),
                    local.format("%H:%M")
                )
            });
        let planning: Vec<_> = [PlanningKind::Scheduled, PlanningKind::Deadline]
            .into_iter()
            .filter_map(|kind| task.date(kind).map(|date| (kind, date)))
            .collect();
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(rgb(p.faint))
            .when(
                self.terminal_view()
                    || matches!(self.view, View::Today | View::Upcoming | View::Someday),
                |el| {
                    el.child(
                        div()
                            .min_w_0()
                            .max_w_full()
                            .truncate()
                            .child(self.page_label(task)),
                    )
                },
            )
            .children(
                planning
                    .into_iter()
                    .filter_map(|(kind, date)| self.planning_chip(task, kind, date, p)),
            )
            .when(!ancestors.is_empty(), |el| {
                el.child(div().min_w_0().max_w_full().truncate().child(ancestors))
            })
            .when_some(activity_time, |el, time| {
                el.child(div().max_w_full().truncate().child(time))
            })
    }

    fn planning_chip(
        &self,
        task: &Task,
        kind: PlanningKind,
        date: NaiveDate,
        p: Palette,
    ) -> Option<Div> {
        let due_soon = self.view == View::Today
            && task.is_active()
            && kind == PlanningKind::Deadline
            && deadline_soon(date, self.today);
        if kind == PlanningKind::Deadline
            && !due_soon
            && task.date(PlanningKind::Scheduled) == Some(date)
        {
            return None;
        }
        let colors = if due_soon {
            Some((p.warning_ink, mixed_color(p.canvas, p.amber, 0.16)))
        } else if task.is_active() && date == self.today {
            Some((p.blue_ink, p.blue_tint))
        } else if task.is_active() && date < self.today {
            Some((p.red, mixed_color(p.canvas, p.red, 0.1)))
        } else {
            None
        };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(6.))
                .px(px(6.))
                .py(px(2.))
                .when_some(colors, |el, (ink, bg)| el.bg(rgb(bg)).text_color(rgb(ink)))
                .child(glyph(
                    if kind == PlanningKind::Scheduled {
                        "icons/calendar.svg"
                    } else {
                        "icons/calendar-clock.svg"
                    },
                    12.,
                    colors.map_or(p.muted, |(ink, _)| ink),
                ))
                .child(self.locale.task_date(date, self.today)),
        )
    }
}
