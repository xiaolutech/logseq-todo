use gpui::{Context, Window};
use logseq_todo::tasks::{Change, View};

use super::TodoApp;
use super::appearance::actions::{TaskAction, ViewAction, ViewActions};

impl From<TaskAction> for Change {
    fn from(action: TaskAction) -> Self {
        match action {
            TaskAction::Complete => Self::Complete,
            TaskAction::Status(status) => Self::Status(status),
            TaskAction::Priority(priority) => Self::Priority(priority),
        }
    }
}

impl TodoApp {
    pub(super) fn view_actions(&self, cx: &Context<Self>) -> ViewActions {
        let this = cx.weak_entity();
        let generation = self.graph_generation;
        ViewActions::new(move |action, window, cx| {
            this.update(cx, |app, cx| {
                if generation == app.graph_generation {
                    app.handle_view_action(action, window, cx);
                }
            })
            .ok();
        })
    }

    fn handle_view_action(
        &mut self,
        action: ViewAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ViewAction::ChooseGraph => self.choose_graph(cx),
            ViewAction::Navigate(view) => self.switch_view(view, window, cx),
            ViewAction::ToggleShortcuts => {
                self.show_shortcuts = !self.show_shortcuts;
                cx.notify();
            }
            ViewAction::SelectTask(id) => {
                if let Some(index) = self.task_index(&id) {
                    self.calendar_popup = None;
                    if self.view != View::Calendar {
                        self.selected = Some(id);
                    }
                    self.show_editor(index, window, cx);
                    cx.notify();
                }
            }
            ViewAction::EditTask(id, change) => self.queue_edit(id, change.into(), cx),
            ViewAction::ActivateTask(id, change) => {
                self.focus.focus(window, cx);
                self.queue_edit(id, change.into(), cx);
            }
            ViewAction::CloseDetails => self.close_editor(window, cx),
            ViewAction::OpenSource(id) => self.jump_to_source(id, cx),
            ViewAction::SetTag(tag) => self.set_tag(tag, cx),
            ViewAction::CalendarDate(date) => self.show_calendar_date(date, cx),
            ViewAction::CalendarMode(mode) => self.switch_calendar_mode(mode, cx),
            ViewAction::OpenDay(day) => {
                self.calendar_popup = Some(day);
                self.focus.focus(window, cx);
                cx.notify();
            }
            ViewAction::CloseDay(day) => {
                if self.calendar_popup == Some(day) {
                    self.calendar_popup = None;
                    cx.notify();
                }
            }
        }
    }
}
