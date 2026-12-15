use gpui::{App, AppContext, Context, Entity, Focusable, KeyDownEvent, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use logseq_todo::tasks::{Task, TaskSearch, View};

use super::TodoApp;
use crate::locale::Locale;

pub(super) struct Filters {
    pub(super) input: Entity<InputState>,
    pub(super) search: TaskSearch,
    _subscription: Subscription,
}

impl Filters {
    pub(super) fn new(
        locale: Locale,
        view: View,
        window: &mut Window,
        cx: &mut Context<TodoApp>,
    ) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(locale.search_placeholder(view)));
        let subscription = cx.subscribe(&input, |app, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                app.set_search(&input.read(cx).value(), cx);
            }
        });
        Self {
            input,
            search: TaskSearch::default(),
            _subscription: subscription,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        !self.search.is_empty()
    }

    pub(super) fn matches(&self, task: &Task) -> bool {
        self.search.matches(task)
    }
}

impl TodoApp {
    /// Keep the search box naming the view it filters. The box outlives both the view and the
    /// language, so every path that changes either one has to say the new scope.
    pub(super) fn sync_search_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.locale.search_placeholder(self.view);
        self.filters.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
    }

    pub(super) fn set_search(&mut self, query: &str, cx: &mut Context<Self>) {
        self.filters.search = TaskSearch::new(query);
        self.selected = None;
        self.list_expansion.clear();
        self.motions.clear();
        self.external_anchor = None;
        self.list.reset(0);
        cx.notify();
    }

    pub(super) fn search_focused(&self, window: &Window, cx: &App) -> bool {
        self.filters
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.filters
            .input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(super) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.filters.input.read(cx).value().is_empty() {
            self.filters
                .input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.set_search("", cx);
        } else {
            return false;
        }
        true
    }

    pub(super) fn search_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && self.search_focused(window, cx) {
            if !self.clear_filter(window, cx) {
                self.focus.focus(window, cx);
            }
            cx.stop_propagation();
        }
    }
}
