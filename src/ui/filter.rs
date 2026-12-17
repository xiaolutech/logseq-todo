use gpui::{
    App, AppContext, Context, Entity, Focusable, KeyDownEvent, Keystroke, Subscription, Window,
};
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

    /// Clear the filter from its button. A filter set without typing has no text in the box to
    /// clear, so reset both the field and the search state before handing the caret back.
    pub(super) fn clear_search_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_filter(window, cx) || self.filters.is_active() {
            if self.filters.is_active() {
                self.set_search("", cx);
            }
            self.focus_search(window, cx);
        }
    }

    /// Every task row the list currently paints, as `(task index, list row index)`.
    fn task_rows(&self) -> Vec<(usize, usize)> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(list_index, entry)| {
                entry.task_index().map(|index| (index, list_index + 1))
            })
            .collect()
    }

    /// The row a list command acts on. Movement keys move the selection; other commands keep
    /// the selected row, or fall back to the first one when nothing is selected.
    pub(super) fn step_selection(&mut self, key: &str, cx: &mut Context<Self>) -> Option<usize> {
        let rows = self.task_rows();
        let last = rows.len().checked_sub(1)?;
        let selected = self.selected.as_ref().and_then(|selected| {
            rows.iter()
                .position(|(index, _)| self.tasks[*index].id() == selected)
        });
        let position = match (key, selected) {
            ("j" | "down", Some(current)) => (current + 1).min(last),
            ("k" | "up", Some(current)) => current.saturating_sub(1),
            (_, Some(current)) => current,
            _ => 0,
        };
        let (index, list_index) = rows[position];
        if matches!(key, "j" | "k" | "down" | "up") {
            self.selected = Some(self.tasks[index].id().clone());
            self.list.scroll_to_reveal_item(list_index);
            cx.notify();
        }
        Some(index)
    }

    /// Carry the keyboard from the search box into the filtered rows, keeping the query.
    ///
    /// The root takes focus so the list's own commands (arrows, Enter, Escape) work on the
    /// selected row again instead of being ignored while the field has the keyboard.
    fn enter_search_results(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.filters.is_active() || self.step_selection(key, cx).is_none() {
            return false;
        }
        self.focus.focus(window, cx);
        true
    }

    /// The text a keystroke would type, or `None` for commands and editing keys.
    ///
    /// Option is a text-producing modifier on layouts that need it: Option+3 is `#` on a UK Mac
    /// keyboard. Its printable `key_char` is therefore text, while a chord with no printable
    /// character (or any Control/Command chord) stays a command.
    fn typed_text(keystroke: &Keystroke) -> Option<&str> {
        if keystroke.modifiers.control || keystroke.modifiers.platform {
            return None;
        }
        let text = keystroke.key_char.as_deref()?;
        (!text.is_empty() && !text.chars().any(|ch| ch.is_control())).then_some(text)
    }

    /// Whether a keystroke is typing into the filtered list. The redirect stays out of pages, the
    /// Zoom and a closed graph; the list root holds the keyboard after Down, and an Option chord
    /// that produced text is still typing when a focused row control has the keyboard.
    fn in_filtered_list(&self, key: &Keystroke, window: &Window) -> bool {
        self.filters.is_active()
            && self.graph_open()
            && self.editor.is_none()
            && self.surface.is_none()
            && (self.focus.is_focused(window)
                || (key.modifiers.alt && Self::typed_text(key).is_some()))
    }

    /// While a query filters the list, typing away from the field returns to it. After Down moves
    /// into the results, the next character refines the query instead of being lost.
    ///
    /// With no result row selected the view shortcuts (digits, `c` and `d`) still win, so
    /// switching views by number keeps working while a filter is active; `/` always opens the
    /// field unmodified.
    pub(super) fn route_typing_to_search(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.in_filtered_list(key, window) {
            return false;
        }
        let Some(text) = Self::typed_text(key) else {
            return false;
        };
        let view_command = matches!(key.key.as_str(), "d" | "c" | "1" | "2" | "3" | "4" | "5");
        // An Option chord is text even when its key label looks like a shortcut: Option+3 is `#`,
        // not "Anytime". Only bare shortcuts keep the keyboard in the list.
        if !key.modifiers.alt && (key.key == "/" || (self.selected.is_none() && view_command)) {
            return false;
        }
        self.focus_search(window, cx);
        let input = self.filters.input.clone();
        input.update(cx, |input, cx| input.insert(text.to_owned(), window, cx));
        true
    }

    pub(super) fn search_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.key == "escape" && self.search_focused(window, cx) {
            if !self.clear_filter(window, cx) {
                self.focus.focus(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        let search_shortcut = key.key == "f"
            && (key.modifiers.platform || key.modifiers.control)
            && !key.modifiers.alt
            && !key.modifiers.shift
            && !key.modifiers.function;
        if search_shortcut {
            // The field handles Ctrl+F as "move right" on some platforms, so take it before the
            // input does. The Zoom's own field and pages keep their keyboard.
            if self.surface.is_none() && self.editor.is_none() && self.graph_open() {
                self.focus_search(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if !self.search_focused(window, cx) {
            if self.route_typing_to_search(key, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if key.modifiers.modified() || !self.filters.is_active() {
            return;
        }
        match key.key.as_str() {
            "down" | "up" => {
                if self.enter_search_results(&key.key, window, cx) {
                    cx.stop_propagation();
                }
            }
            "enter" => {
                if let Some(index) = self.step_selection("enter", cx) {
                    self.show_editor(index, window, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }
}
