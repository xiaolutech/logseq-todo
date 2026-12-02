use std::rc::Rc;

use chrono::NaiveDate;
use gpui::{App, Window};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{
    presentation::CalendarMode,
    tasks::{Tag, TaskId, View},
};

use crate::ui::events::EventHandler;

#[derive(Clone, Copy)]
pub(in crate::ui) enum TaskAction {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
}

#[derive(Clone)]
pub(in crate::ui) enum ViewAction {
    ChooseGraph,
    Navigate(View),
    ToggleShortcuts,
    SelectTask(TaskId),
    EditTask(TaskId, TaskAction),
    ActivateTask(TaskId, TaskAction),
    CloseDetails,
    OpenSource(TaskId),
    SetTag(Option<Tag>),
    CalendarDate(NaiveDate),
    CalendarMode(CalendarMode),
    OpenDay(NaiveDate),
    CloseDay(NaiveDate),
}

type Dispatch = dyn Fn(ViewAction, &mut Window, &mut App);

/// The view boundary carries intent, not a reference to application state.
#[derive(Clone)]
pub(in crate::ui) struct ViewActions(Rc<Dispatch>);

impl ViewActions {
    pub(in crate::ui) fn new(
        dispatch: impl Fn(ViewAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self(Rc::new(dispatch))
    }

    pub(super) fn emit(&self, action: ViewAction, window: &mut Window, cx: &mut App) {
        (self.0)(action, window, cx);
    }

    pub(super) fn map<E: Clone + 'static>(
        &self,
        map: impl Fn(E) -> ViewAction + 'static,
    ) -> EventHandler<E> {
        let actions = self.clone();
        EventHandler::new(move |action, window, cx| actions.emit(action, window, cx)).map(map)
    }

    pub(super) fn listener<E>(
        &self,
        action: ViewAction,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        self.map(|action| action).listener(action)
    }

    pub(super) fn stopping_listener<E>(
        &self,
        action: ViewAction,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        self.map(|action| action).stopping_listener(action)
    }
}
