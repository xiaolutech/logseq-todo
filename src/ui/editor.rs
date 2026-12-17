//! The task zoom's draft and planning inputs.

use gpui::{Context, Entity, Focusable, KeyDownEvent, Subscription, Window, prelude::*};
use gpui_component::input::{InputEvent, TextareaState};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::{Cadence, Change, Repeat, RepeatUnit, TaskId};

use super::components::task::MetaField;
use super::components::task::{RepeatEditorAction, repeat_target};

/// The largest count the editor offers. Logseq's grammar accepts ten digits; a rhythm longer than
/// a century is not a schedule anyone means, and the field stays typeable rather than refusing.
const MAX_REPEAT_COUNT: u32 = 999;

use super::TodoApp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AfterSave {
    Close,
    Open(TaskId),
}

pub(super) struct Editor {
    pub(super) task: TaskId,
    pub(super) input: Entity<TextareaState>,
    pub(super) after_save: Option<AfterSave>,
    /// The repeat editor, open only while the reader is setting a rhythm by hand.
    pub(super) repeat: Option<RepeatDraft>,
    /// The outline block being edited in place.
    pub(super) block: Option<super::outliner::BlockDraft>,
    /// Closed blocks whose last write has not landed yet.
    pub(super) parked: Vec<super::outliner::BlockDraft>,
    /// Empty fields the reader asked to see in the metadata line.
    pub(super) revealed: Vec<MetaField>,
    _subscriptions: Vec<Subscription>,
}

/// A repetition being edited by hand: what the four menu rhythms cannot express.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RepeatDraft {
    /// The field the repetition is written to.
    pub(super) kind: PlanningKind,
    pub(super) cadence: Cadence,
    pub(super) count: u32,
    pub(super) unit: RepeatUnit,
}

impl RepeatDraft {
    pub(super) fn from_repeat(kind: PlanningKind, repeat: Option<Repeat>) -> Self {
        match repeat {
            Some(repeat) => Self {
                kind,
                cadence: repeat.cadence,
                count: repeat.every.count,
                unit: repeat.every.unit,
            },
            // A task with no rhythm starts at the one a weekly review means, which is also the
            // most common repeater in a graph: a step that skips every occurrence already missed.
            None => Self {
                kind,
                cadence: Cadence::UntilFuture,
                count: 1,
                unit: RepeatUnit::Week,
            },
        }
    }

    pub(super) fn repeat(self) -> Repeat {
        Repeat::new(self.cadence, self.count, self.unit)
    }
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
        if self.external_draft.is_some()
            || self.editor.as_ref().is_some_and(|editor| editor.task == id)
        {
            return;
        }
        self.close_block(cx);
        if self.busy() {
            if let Some(editor) = &mut self.editor {
                editor.after_save = Some(AfterSave::Open(id));
            }
            return;
        }
        if self.save_editor(cx) {
            if let Some(editor) = &mut self.editor {
                editor.after_save = Some(AfterSave::Open(id));
            }
            return;
        }
        self.open_editor(index, None, window, cx);
    }

    /// Put the Zoom's title editor on the task at `index`, seeded with `seed` or its on-disk text.
    fn open_editor(
        &mut self,
        index: usize,
        seed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.tasks.get(index).map(|task| task.id().clone()) else {
            return;
        };
        let title = seed.unwrap_or_else(|| self.tasks[index].editable_text());
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .soft_wrap(true)
                .default_value(title)
        });
        let subscriptions = vec![
            // Auto-grow geometry must reflow the zoom even before the title receives focus.
            cx.observe(&input, |_, _, cx| cx.notify()),
            cx.subscribe_in(&input, window, |app, _, event, _, cx| match event {
                InputEvent::Focus => cx.notify(),
                InputEvent::Blur => {
                    app.save_editor(cx);
                    cx.notify();
                }
                _ => {}
            }),
        ];
        self.open_after_save = None;
        self.editor = Some(Editor {
            task: id,
            input,
            after_save: None,
            repeat: None,
            block: None,
            parked: Vec::new(),
            revealed: Vec::new(),
            _subscriptions: subscriptions,
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Reopen the task a recovered draft came from, seeded with the draft's text.
    ///
    /// Only the banner's explicit action gets here; the ordinary `show_editor` still refuses
    /// while a draft is held, so a row click cannot open the conflicting task by accident. The
    /// draft stays held until a save of it lands or the reader dismisses it.
    pub(super) fn reopen_draft_task(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(draft) = self.external_draft.clone() else {
            return false;
        };
        if self.opening.is_some() || self.root.as_deref() != Some(draft.graph.as_path()) {
            return false;
        }
        let Some(index) = self.task_index(&draft.task) else {
            return false;
        };
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.task == draft.task)
        {
            return true;
        }
        if self.editor.is_some() {
            // The draft can be for a subtask of the open Zoom, held when its outline title write
            // was refused. Leave that Zoom the way moving to another task does: save what it
            // holds, and open the draft's task once that write lands.
            self.close_block(cx);
            if self.busy() || self.save_editor(cx) {
                if let Some(editor) = &mut self.editor {
                    editor.after_save = Some(AfterSave::Open(draft.task.clone()));
                }
                return false;
            }
            self.editor = None;
        }
        self.open_editor(index, Some(draft.text), window, cx);
        true
    }

    /// Write a planning day picked under its chip and close that chip's calendar.
    pub(super) fn set_planned(
        &mut self,
        kind: PlanningKind,
        day: Option<chrono::NaiveDate>,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let task = editor.task.clone();
        if let Some(index) = self.task_index(&task)
            && self.tasks[index].date(kind) != day
        {
            self.update_graph(Some((index, Change::Planning(kind, day))), cx);
        }
        cx.notify();
    }

    /// Open the hand-written repeat editor on the task, seeded from what the block wrote.
    pub(super) fn open_repeat_editor(&mut self, id: &TaskId, cx: &mut Context<Self>) {
        let Some(index) = self.task_index(id) else {
            return;
        };
        let (kind, repeat) = repeat_target(&self.tasks[index]);
        if let Some(editor) = self.editor.as_mut().filter(|editor| editor.task == *id) {
            editor.repeat = Some(RepeatDraft::from_repeat(kind, repeat));
            cx.notify();
        }
    }

    /// Apply one change to the open repeat draft, and write it when asked.
    ///
    /// The task's own field decides where the rhythm goes, resolved here rather than passed in, so
    /// a write always lands on the stamp the pane is showing.
    pub(super) fn repeat_change(&mut self, action: RepeatEditorAction, cx: &mut Context<Self>) {
        let Some(id) = self.editor.as_ref().map(|editor| editor.task.clone()) else {
            return;
        };
        let Some(index) = self.task_index(&id) else {
            return;
        };
        let (kind, _) = repeat_target(&self.tasks[index]);
        let Some(editor) = self.editor.as_mut().filter(|editor| editor.task == id) else {
            return;
        };
        let Some(draft) = editor.repeat.as_mut() else {
            return;
        };
        match action {
            RepeatEditorAction::Count(count) => draft.count = count.clamp(1, MAX_REPEAT_COUNT),
            RepeatEditorAction::Unit(unit) => draft.unit = unit,
            RepeatEditorAction::Cadence(cadence) => draft.cadence = cadence,
            RepeatEditorAction::Close => {
                editor.repeat = None;
                cx.notify();
                return;
            }
            // Both writes close the editor first: the pane it belonged to is about to be rebuilt
            // from the tasks the write returns.
            RepeatEditorAction::Clear => {
                editor.repeat = None;
                self.update_graph(Some((index, Change::Repeat(kind, None))), cx);
                return;
            }
            RepeatEditorAction::Save => {
                let repeat = draft.repeat();
                editor.repeat = None;
                self.update_graph(Some((index, Change::Repeat(kind, Some(repeat)))), cx);
                return;
            }
        }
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
        self.open_after_save = None;
        self.close_block(cx);
        // A refused block write reopens its draft, so the Zoom stays until its writes land.
        if self.save_editor(cx) || self.drafts_waiting(None) {
            if let Some(editor) = &mut self.editor {
                editor.after_save = Some(AfterSave::Close);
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
        if self.block_key_down(event, window, cx) {
            cx.stop_propagation();
            return;
        }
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
