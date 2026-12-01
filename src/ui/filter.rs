use gpui::{App, AppContext, Context, Entity, Focusable, KeyDownEvent, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use logseq_todo::tasks::{Tag, Task, TaskSearch};

use super::TodoApp;
use crate::locale::Locale;

pub(super) struct Filters {
    pub(super) input: Entity<InputState>,
    pub(super) search: TaskSearch,
    pub(super) tag: Option<Tag>,
    _subscription: Subscription,
}

impl Filters {
    pub(super) fn new(locale: Locale, window: &mut Window, cx: &mut Context<TodoApp>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(locale.text("search-tasks")));
        let subscription = cx.subscribe(&input, |app, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                app.set_search(&input.read(cx).value(), cx);
            }
        });
        Self {
            input,
            search: TaskSearch::default(),
            tag: None,
            _subscription: subscription,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        !self.search.is_empty() || self.tag.is_some()
    }

    pub(super) fn matches(&self, task: &Task) -> bool {
        self.search.matches(task)
            && self
                .tag
                .as_ref()
                .is_none_or(|selected| task.tags().iter().any(|tag| tag.key == selected.key))
    }
}

impl TodoApp {
    pub(super) fn set_search(&mut self, query: &str, cx: &mut Context<Self>) {
        self.filters.search = TaskSearch::new(query);
        self.filters_changed(cx);
    }

    pub(super) fn set_tag(&mut self, tag: Option<Tag>, cx: &mut Context<Self>) {
        self.filters.tag = tag;
        self.filters_changed(cx);
    }

    fn filters_changed(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.motion = None;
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
        self.list.scroll_to_reveal_item(0);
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
        } else if self.filters.tag.is_some() {
            self.set_tag(None, cx);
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
