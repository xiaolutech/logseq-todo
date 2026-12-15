//! Status motion and the undo toast: the animation a finished edit leaves behind.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{Context, FocusHandle, Pixels};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{Change, StatusUndo, Task};

use super::TodoApp;

pub(super) const STATUS_ANIMATION: Duration = Duration::from_millis(200);
const LEAVE_HOLD: Duration = Duration::from_millis(1500);
pub(super) const LEAVE_ANIMATION: Duration = Duration::from_millis(250);
const UNDO_TIMEOUT: Duration = Duration::from_secs(5);

static NEXT_MOTION: AtomicU64 = AtomicU64::new(0);

pub(super) struct StatusMotion {
    id: u64,
    pub(super) before: Task,
    pub(super) leaving: bool,
    pub(super) collapsing: bool,
    pub(super) height: Option<Pixels>,
}

pub(super) struct UndoStatus {
    pub(super) shown: Instant,
    pub(super) focus: FocusHandle,
    pub(super) task: Task,
    pub(super) undo: StatusUndo,
}

impl TodoApp {
    pub(super) fn row_motion(&self, task: &Task) -> Option<&StatusMotion> {
        self.motions
            .iter()
            .find(|motion| motion.before.same_position(task))
    }

    pub(super) fn row_leaving(&self, task: &Task) -> bool {
        self.row_motion(task).is_some_and(|motion| motion.leaving)
    }

    pub(super) fn animate_status(
        &mut self,
        before: Task,
        after: &Task,
        undo: Option<StatusUndo>,
        cx: &mut Context<Self>,
    ) {
        if let Some(undo) = undo {
            self.show_undo(after, undo, cx);
        }
        if after.status != TaskMarker::Done {
            self.completed
                .retain(|(_, task)| !task.same_position(after));
        }
        let leaving = self.view.includes(&before, self.today, self.horizon())
            && !self.view.includes(after, self.today, self.horizon());
        if leaving
            && after.status == TaskMarker::Done
            && !self.view.matches_date(after, self.today, self.horizon())
        {
            self.completed.push((self.view, after.clone()));
        }
        let id = NEXT_MOTION.fetch_add(1, Ordering::Relaxed);
        let height = self
            .tasks
            .iter()
            .position(|task| before.same_position(task))
            .and_then(|index| {
                self.entries
                    .iter()
                    .position(|entry| entry.task_index() == Some(index))
            })
            .and_then(|entry| self.list.bounds_for_item(entry + 1))
            .map(|bounds| bounds.size.height);
        self.motions
            .retain(|motion| !motion.before.same_position(&before));
        self.motions.push(StatusMotion {
            id,
            before,
            leaving,
            collapsing: false,
            height,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(if leaving {
                    LEAVE_HOLD
                } else {
                    STATUS_ANIMATION
                })
                .await;
            if leaving {
                this.update(cx, |app, cx| {
                    if let Some(motion) = app.motions.iter_mut().find(|motion| motion.id == id) {
                        motion.collapsing = true;
                        cx.notify();
                    }
                })
                .ok();
                cx.background_executor().timer(LEAVE_ANIMATION).await;
            }
            this.update(cx, |app, cx| {
                let before_len = app.motions.len();
                app.motions.retain(|motion| motion.id != id);
                if app.motions.len() != before_len {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn show_undo(&mut self, task: &Task, undo: StatusUndo, cx: &mut Context<Self>) {
        let shown = Instant::now();
        self.undo = Some(UndoStatus {
            shown,
            focus: cx.focus_handle(),
            task: task.clone(),
            undo,
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(UNDO_TIMEOUT).await;
                let keep = this
                    .update(cx, |app, cx| {
                        let Some(undo) = app.undo.as_ref().filter(|undo| undo.shown == shown)
                        else {
                            return false;
                        };
                        let focus = undo.focus.clone();
                        let focused = cx.windows().into_iter().any(|window| {
                            window
                                .update(cx, |_, window, _| focus.is_focused(window))
                                .unwrap_or(false)
                        });
                        if focused {
                            return true;
                        }
                        app.undo = None;
                        cx.notify();
                        false
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn undo_status(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if let Some(UndoStatus { task, undo, .. }) = self.undo.take()
            && let Some(index) = self
                .tasks
                .iter()
                .position(|current| task.same_position(current))
        {
            self.motions
                .retain(|motion| !motion.before.same_position(&task));
            self.update_graph(Some((index, Change::Undo(Box::new(undo)))), cx);
        }
    }
}
