//! The task zoom's draft and planning inputs.

use gpui::{Context, Entity, Focusable, KeyDownEvent, Subscription, Window, prelude::*};
use gpui_component::{
    calendar::Date,
    date_picker::{DatePickerEvent, DatePickerState, DateTime},
    input::{InputEvent, TextareaState},
};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::{Change, TaskId};

use super::TodoApp;
use super::day::{from_civil, to_civil};

pub(super) struct Editor {
    pub(super) task: TaskId,
    pub(super) input: Entity<TextareaState>,
    pub(super) dates: [Entity<DatePickerState>; 2],
    pub(super) close_after_save: bool,
    _subscriptions: Vec<Subscription>,
}

impl TodoApp {
    pub(super) fn show_editor(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.tasks.get(index).map(|task| task.id().clone()) else {
            return;
        };
        if self.busy()
            || self.external_draft.is_some()
            || self.editor.as_ref().is_some_and(|editor| editor.task == id)
        {
            return;
        }
        if self.save_editor(cx) {
            return;
        }
        let task = &self.tasks[index];
        let title = task.editable_text();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .soft_wrap(true)
                .default_value(title)
        });
        let mut subscriptions = vec![
            // Auto-grow geometry must reflow the zoom even before the title receives focus.
            cx.observe(&input, |_, _, cx| cx.notify()),
            cx.subscribe_in(&input, window, |app, _, event, _, cx| {
                if matches!(event, InputEvent::Blur) {
                    app.save_editor(cx);
                }
            }),
        ];
        let dates = [PlanningKind::Scheduled, PlanningKind::Deadline].map(|kind| {
            let day = self.tasks[index].date(kind);
            let picker = cx.new(|cx| {
                let mut picker = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
                picker.set_date(Date::Single(day.map(to_civil)), window, cx);
                picker
            });
            subscriptions.push(
                cx.subscribe_in(&picker, window, move |app, _, event, _, cx| {
                    if let DatePickerEvent::Change(DateTime::Single(day)) = event
                        && let day = day.map(|day| from_civil(day.date()))
                        && let Some(editor) = &app.editor
                        && let Some(index) = app.task_index(&editor.task)
                        && app.tasks[index].date(kind) != day
                    {
                        app.update_graph(Some((index, Change::Planning(kind, day))), cx);
                    }
                }),
            );
            picker
        });
        self.editor = Some(Editor {
            task: id,
            input,
            dates,
            close_after_save: false,
            _subscriptions: subscriptions,
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn save_editor(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editor) = &self.editor else {
            return false;
        };
        let title = editor.input.read(cx).value().to_string();
        let Some(index) = self.task_index(&editor.task) else {
            return false;
        };
        if title.trim() == self.tasks[index].editable_text() {
            return false;
        }
        self.update_graph(Some((index, Change::Title(title))), cx);
        true
    }

    pub(super) fn task_index(&self, id: &TaskId) -> Option<usize> {
        self.tasks.iter().position(|task| task.id() == id)
    }

    pub(super) fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_editor(cx) {
            if let Some(editor) = &mut self.editor {
                editor.close_after_save = true;
            }
            return;
        }
        self.editor = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn editor_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.input.read(cx).focus_handle(cx).is_focused(window))
        {
            let key = &event.keystroke;
            match key.key.as_str() {
                "enter" if key.modifiers.platform || key.modifiers.control => {
                    self.save_editor(cx);
                    cx.stop_propagation();
                }
                "escape" => {
                    self.close_editor(window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        }
    }
}
