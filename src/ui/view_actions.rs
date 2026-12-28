use std::rc::Rc;

use chrono::NaiveDate;
use gpui::{App, Context, Window};
use logseq_graph::domain::PlanningKind;
use logseq_todo::{
    presentation::CalendarMode,
    tasks::{BlockFold, Change, Repeat, TaskId, View},
};

use super::TodoApp;
use super::components::task::{
    BlockTarget, MetaField, RepeatEditorAction, RowPicker, RowPickerOpen, TaskAction,
};
use super::events::EventHandler;

/// What the repeat menu's "custom" entry asks for.
///
/// There is one direction only: the editor closes itself (a nested save, clear or cancel is a
/// change of its own, not a state the host has to be told to leave).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditRepeat {
    Open,
}

#[derive(Clone)]
pub(super) enum ViewAction {
    ChooseGraph,
    Navigate(View),
    SelectTask(TaskId),
    /// Zoom into a task from inside the Zoom, leaving the list's selection where it is.
    ZoomInto(TaskId),
    EditBlock(TaskId, BlockTarget),
    RevealField(MetaField),
    /// Open or close the calendar under one planning chip of the Zoom.
    SetDate(PlanningKind, Option<NaiveDate>),
    ExpandListSubtasks(TaskId, bool),
    FoldBlock(TaskId, BlockFold, bool),
    EditTask(TaskId, TaskAction),
    ActivateTask(TaskId, TaskAction),
    /// Select a row without opening its details, as a right click on it does.
    FocusRow(TaskId),
    /// Open one of the row's action pickers (status, priority, scheduled, deadline).
    OpenRowPicker(TaskId, RowPickerOpen),
    /// A row picker closed; only the picker that is open may clear it.
    CloseRowPicker(TaskId, RowPicker),
    /// Open the task's source block in Logseq.
    OpenInLogseq(TaskId),
    /// Open or close the hand-written repeat editor for one task.
    EditRepeat(TaskId, EditRepeat),
    /// One change inside that editor: a count, a unit, a cadence, or save/clear/close.
    RepeatEditor(TaskId, RepeatEditorAction),
    CloseDetails,
    /// Show the open task as the full-page Zoom, or back beside the list.
    OpenFullPage,
    OpenInPane,
    /// Clear the active search filter and put the caret back in the search box.
    ClearSearch,
    CalendarDate(NaiveDate),
    CalendarMode(CalendarMode),
    OpenDay(NaiveDate),
    CloseDay(NaiveDate),
}

type Dispatch = dyn Fn(ViewAction, &mut Window, &mut App);

#[derive(Clone)]
pub(super) struct ViewActions(Rc<Dispatch>);

impl ViewActions {
    fn new(dispatch: impl Fn(ViewAction, &mut Window, &mut App) + 'static) -> Self {
        Self(Rc::new(dispatch))
    }

    pub(super) fn map<E: Clone + 'static>(
        &self,
        map: impl Fn(E) -> ViewAction + 'static,
    ) -> EventHandler<E> {
        let actions = self.clone();
        EventHandler::new(move |event, window, cx| (actions.0)(map(event), window, cx))
    }

    /// Run one action through the same dispatch path the views use.
    #[cfg(test)]
    pub(super) fn emit(&self, action: ViewAction, window: &mut Window, cx: &mut App) {
        (self.0)(action, window, cx);
    }
}

impl From<TaskAction> for Change {
    fn from(action: TaskAction) -> Self {
        match action {
            TaskAction::Complete => Self::Complete,
            TaskAction::Status(status) => Self::Status(status),
            TaskAction::Priority(priority) => Self::Priority(priority),
            TaskAction::Planning(kind, day) => Self::Planning(kind, day),
            TaskAction::Repeat(kind, repeat) => Self::Repeat(
                kind,
                repeat.map(|(cadence, count, unit)| Repeat::new(cadence, count, unit)),
            ),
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
            ViewAction::ChooseGraph => self.choose_graph(window, cx),
            ViewAction::Navigate(view) => self.switch_view(view, window, cx),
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
            ViewAction::ZoomInto(id) => {
                if let Some(index) = self.task_index(&id) {
                    self.show_editor(index, window, cx);
                    cx.notify();
                }
            }
            ViewAction::EditBlock(owner, target) => self.edit_block(owner, target, window, cx),
            ViewAction::RevealField(field) => {
                if let Some(editor) = &mut self.editor
                    && !editor.revealed.contains(&field)
                {
                    editor.revealed.push(field);
                    cx.notify();
                }
            }
            ViewAction::SetDate(kind, day) => self.set_planned(kind, day, cx),
            ViewAction::EditTask(id, change) => self.queue_edit(id, change.into(), cx),
            ViewAction::FoldBlock(id, block, collapsed) => {
                let id = self
                    .tasks
                    .iter()
                    .find(|task| task.fold() == &block)
                    .map(|task| task.id().clone())
                    .unwrap_or(id);
                self.queue_edit(id, Change::FoldBlock(block, collapsed), cx);
            }
            ViewAction::ExpandListSubtasks(id, expanded) => {
                self.list_expansion.insert(id.clone(), expanded);
                self.selected = Some(id);
                self.focus.focus(window, cx);
                cx.notify();
            }
            ViewAction::ActivateTask(id, change) => {
                self.focus.focus(window, cx);
                self.queue_edit(id, change.into(), cx);
            }
            ViewAction::FocusRow(id) => {
                if self.task_index(&id).is_some() {
                    self.calendar_popup = None;
                    self.selected = Some(id);
                    self.row_picker = None;
                    self.focus.focus(window, cx);
                    cx.notify();
                }
            }
            ViewAction::OpenRowPicker(id, picker) => {
                if let Some(index) = self.task_index(&id)
                    && self.row_editable(&self.tasks[index])
                    && self.task_in_view(&self.tasks[index])
                {
                    self.selected = Some(id.clone());
                    self.row_picker = Some((id, picker));
                    cx.notify();
                }
            }
            ViewAction::CloseRowPicker(id, picker) => {
                if self
                    .row_picker
                    .as_ref()
                    .is_some_and(|(open, open_picker)| *open == id && open_picker.picker == picker)
                {
                    self.row_picker = None;
                    cx.notify();
                }
            }
            ViewAction::OpenInLogseq(id) => self.jump_to_source(id, cx),
            ViewAction::EditRepeat(id, EditRepeat::Open) => self.open_repeat_editor(&id, cx),
            ViewAction::RepeatEditor(id, action) => {
                if self.editor.as_ref().is_some_and(|editor| editor.task == id) {
                    self.repeat_change(action, cx);
                }
            }
            ViewAction::CloseDetails => self.close_editor(window, cx),
            ViewAction::OpenFullPage => self.open_full_page(window, cx),
            ViewAction::OpenInPane => self.open_in_pane(window, cx),
            ViewAction::ClearSearch => self.clear_search_filter(window, cx),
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
