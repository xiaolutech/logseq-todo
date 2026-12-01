mod activity;
mod appearance;
mod command;
mod watch;

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};

use chrono::{Local, NaiveDate};
use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, ListAlignment, ListOffset, ListState,
    PathPromptOptions, Pixels, Subscription, Timer, Window, prelude::*, px,
};
use gpui_component::{
    Theme, ThemeMode,
    calendar::Date,
    date_picker::{DatePickerEvent, DatePickerState},
    input::{InputEvent, InputState},
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::presentation::{
    Group, STATUS_ORDER, completed_in_view, populated_statuses, task_group, terminal_view,
    work_status,
};
use logseq_todo::tasks::{Change, StatusUndo, Task, TaskId, TaskStore, View};

use crate::locale::Locale;
use activity::Activity;
use command::Command;

const STATUS_ANIMATION: Duration = Duration::from_millis(200);
const LEAVE_HOLD: Duration = Duration::from_millis(1500);
const LEAVE_ANIMATION: Duration = Duration::from_millis(250);
const UNDO_TIMEOUT: Duration = Duration::from_secs(5);

struct StatusMotion {
    started: Instant,
    before: Task,
    leaving: bool,
    collapsing: bool,
    height: Option<Pixels>,
}

struct UndoStatus {
    shown: Instant,
    task: Task,
    undo: StatusUndo,
}

struct Editor {
    task: TaskId,
    input: Entity<InputState>,
    dates: [Entity<DatePickerState>; 2],
    close_after_save: bool,
    _subscriptions: Vec<Subscription>,
}

pub struct TodoApp {
    locale: Locale,
    store: Option<TaskStore>,
    root: Option<PathBuf>,
    tasks: Vec<Task>,
    view: View,
    today: NaiveDate,
    pending: VecDeque<Command>,
    in_flight: bool,
    error: Option<String>,
    editor: Option<Editor>,
    focus: FocusHandle,
    list: ListState,
    selected: Option<TaskId>,
    dark: bool,
    compact: bool,
    activity: Activity,
    sync_dates: bool,
    motion: Option<StatusMotion>,
    undo: Option<UndoStatus>,
    completed: Vec<(View, Task)>,
    show_completed: bool,
    entries: Vec<appearance::Entry>,
    watcher: Option<(notify::RecommendedWatcher, gpui::Task<()>)>,
    external_anchor: Option<(ListOffset, Option<(TaskId, bool)>)>,
    external_draft: Option<String>,
    sync_title: bool,
}

impl TodoApp {
    pub fn new(locale: Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        Self {
            locale,
            store: None,
            root: None,
            tasks: Vec::new(),
            view: View::Today,
            today: Local::now().date_naive(),
            pending: VecDeque::new(),
            in_flight: false,
            error: None,
            editor: None,
            focus,
            list: ListState::new(0, ListAlignment::Top, px(240.)),
            selected: None,
            dark: false,
            compact: false,
            activity: Activity::default(),
            sync_dates: false,
            motion: None,
            undo: None,
            completed: Vec::new(),
            show_completed: false,
            entries: Vec::new(),
            watcher: None,
            external_anchor: None,
            external_draft: None,
            sync_title: false,
        }
    }

    /// Whether any work is queued or running; every disabled control and loading line reads this.
    fn busy(&self) -> bool {
        self.in_flight || !self.pending.is_empty()
    }

    /// Queues one command and lets the worker take it if it is idle.
    ///
    /// Returns whether the command is queued; one issued for the previous graph while an open is
    /// pending is discarded.
    fn enqueue(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let queued = command::enqueue(&mut self.pending, command);
        self.pump(cx);
        cx.notify();
        queued
    }

    /// Runs exactly one command at a time against the store.
    ///
    /// Each command takes the store and its completion pumps the next, so two commands can never
    /// touch the store at once and queued work is never dropped.
    fn pump(&mut self, cx: &mut Context<Self>) {
        while !self.in_flight {
            let Some(command) = self.pending.pop_front() else {
                return;
            };
            match command {
                Command::Open(path) => {
                    self.in_flight = true;
                    self.spawn_open(path, cx);
                }
                Command::Edit { id, change } => {
                    let Some(index) = self.task_index(&id) else {
                        // The task is gone: a refresh removed it, or a title edit rewrote an
                        // idless task's id.
                        continue;
                    };
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    let target = self.tasks[index].clone();
                    self.in_flight = true;
                    self.spawn_edit(store, target, change, cx);
                }
                Command::Refresh(changes) => {
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    self.spawn_refresh(store, changes, cx);
                }
            }
        }
    }

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.error = None;
        self.editor = None;
        self.selected = None;
        self.list.reset(0);
        self.enqueue(Command::Open(path), cx);
    }

    fn spawn_open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let today = Local::now().date_naive();
        let operation = cx.background_executor().spawn(async move {
            let path = path.canonicalize()?;
            let watcher = watch::watch(&path);
            let mut store = TaskStore::open(&path)?;
            let tasks = store.list(today, false)?;
            let activity = Activity::open(store.root());
            Ok::<_, anyhow::Error>((store, tasks, activity, watcher))
        });
        cx.spawn(async move |this, cx| {
            let result = operation.await;
            this.update(cx, |app, cx| {
                app.in_flight = false;
                match result {
                    Ok((store, tasks, activity, watcher)) => {
                        app.watcher = None;
                        let root = store.root().to_owned();
                        match watcher {
                            Ok((watcher, events)) => {
                                app.watcher = Some((watcher, watch::listen(root, events, cx)));
                            }
                            Err(error) => {
                                app.error = Some(app.locale.error("error-watch-graph", error));
                            }
                        }
                        app.root = Some(store.root().to_owned());
                        app.store = Some(store);
                        app.tasks = tasks;
                        app.view = View::Today;
                        app.motion = None;
                        app.undo = None;
                        app.completed.clear();
                        app.show_completed = false;
                        app.today = today;
                        app.activity = activity.unwrap_or_else(|error| {
                            app.error = Some(app.locale.error("error-load-activity", error));
                            Activity::default()
                        });
                    }
                    Err(error) => {
                        app.error = Some(app.locale.error("error-open-graph", error));
                    }
                }
                app.pump(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn choose_graph(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.locale.text("open-graph").into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picker.await;
            this.update(cx, |app, cx| match picked {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        app.open(path, cx);
                    }
                }
                Ok(Err(error)) => {
                    app.error = Some(app.locale.error("error-folder-picker", error));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    /// Queues an edit of the task at `index`, or a full refresh when no change is given.
    fn update_graph(&mut self, change: Option<(usize, Change)>, cx: &mut Context<Self>) {
        let change =
            change.and_then(|(index, change)| Some((self.tasks.get(index)?.id().clone(), change)));
        let command = match change {
            Some((id, change)) => Command::Edit { id, change },
            None => Command::Refresh(watch::FileChanges::everything()),
        };
        // Only an action that is actually queued clears a message the user has not read yet.
        if self.enqueue(command, cx) {
            self.error = None;
        }
    }

    fn spawn_edit(
        &mut self,
        mut store: TaskStore,
        target: Task,
        change: Change,
        cx: &mut Context<Self>,
    ) {
        let today = Local::now().date_naive();
        let before = target.clone();
        let operation = cx.background_executor().spawn(async move {
            let (edited, error) = match store.edit(&target, change) {
                Ok(undo) => (Some((target, undo)), None),
                Err(error) => (None, Some(error)),
            };
            let tasks = store.list(today, error.is_some());
            (store, tasks, edited, error)
        });
        cx.spawn(async move |this, cx| {
            let (store, tasks, edited, edit_error) = operation.await;
            this.update(cx, |app, cx| {
                app.in_flight = false;
                app.store = Some(store);
                app.error = edit_error
                    .as_ref()
                    .map(|error| app.locale.edit_error(error));
                match tasks {
                    Ok(tasks) => {
                        app.apply_edit(tasks, today, &before, edited, edit_error.is_none(), cx);
                    }
                    Err(error) => app.error = Some(app.locale.error("error-refresh", error)),
                }
                app.pump(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Applies one completed edit: activity, animation, undo toast and editor bookkeeping.
    fn apply_edit(
        &mut self,
        tasks: Vec<Task>,
        today: NaiveDate,
        target: &Task,
        edited: Option<(Task, Option<StatusUndo>)>,
        edit_ok: bool,
        cx: &mut Context<Self>,
    ) {
        self.today = today;
        self.sync_dates = true;
        let after = tasks.iter().find(|task| target.same_position(task));
        let edited_id = after.map(|task| task.id().clone());
        if let Some((before, undo)) = edited
            && let Some(after) = after
        {
            if let Err(error) = self.activity.record(&before, after) {
                self.error = Some(self.locale.error("error-record-activity", error));
            }
            if before.status != after.status {
                self.animate_status(before, after, undo, cx);
            } else if let Some(undo) = undo {
                self.show_undo(after, undo, cx);
            }
        }
        self.tasks = tasks;
        // A title edit rewrites an idless task's text, so it gets a new id.
        if let Some(editor) = &mut self.editor
            && *target.id() == editor.task
            && let Some(after) = edited_id
        {
            editor.task = after;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| self.task_index(&editor.task).is_none())
        {
            self.editor = None;
        }
        if edit_ok
            && let Some(editor) = &self.editor
            && editor.close_after_save
            && self.task_index(&editor.task).is_some_and(|index| {
                editor.input.read(cx).value().trim() == self.tasks[index].editable_text()
            })
        {
            self.editor = None;
        }
    }

    /// Queues a reload after the file watcher reported external changes.
    fn refresh(&mut self, changes: watch::FileChanges, cx: &mut Context<Self>) {
        self.enqueue(Command::Refresh(changes), cx);
    }

    fn spawn_refresh(
        &mut self,
        mut store: TaskStore,
        changes: watch::FileChanges,
        cx: &mut Context<Self>,
    ) {
        let today = Local::now().date_naive();
        let operation = cx.background_executor().spawn(async move {
            let tasks = if changes.full {
                store.list(today, true).map(Some)
            } else {
                store.reload_paths(today, &changes.paths.into_iter().collect::<Vec<_>>())
            };
            (store, tasks)
        });
        cx.spawn(async move |this, cx| {
            let (store, tasks) = operation.await;
            this.update(cx, |app, cx| {
                app.in_flight = false;
                app.store = Some(store);
                match tasks {
                    Ok(Some(tasks)) => app.apply_external(tasks, today, cx),
                    Ok(None) => {}
                    Err(error) => app.error = Some(app.locale.error("error-refresh", error)),
                }
                app.pump(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_external(&mut self, tasks: Vec<Task>, today: NaiveDate, cx: &mut Context<Self>) {
        let offset = self.list.logical_scroll_top();
        // Entries are rebuilt from fresh indexes, so the anchor row travels as a task id.
        let anchor = offset
            .item_ix
            .checked_sub(1)
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| {
                let (index, section) = entry.anchor()?;
                Some((self.tasks.get(index)?.id().clone(), section))
            });
        if let Some(editor) = &self.editor
            && let Some(previous) = self.tasks.iter().find(|task| task.id() == &editor.task)
        {
            let found = tasks.iter().find(|task| task.id() == &editor.task);
            let draft = editor.input.read(cx).value().to_string();
            let changed = found.is_none_or(|task| !previous.same_text(task));
            if changed && draft.trim() != previous.editable_text() {
                // An external rewrite must not swallow the user's unsaved text.
                self.external_draft = Some(draft);
                self.editor = None;
            } else if found.is_none() {
                self.editor = None;
            } else {
                self.sync_title = changed;
            }
        }
        self.tasks = tasks;
        self.today = today;
        self.sync_dates = true;
        self.external_anchor = Some((offset, anchor));
    }

    fn animate_status(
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
        let leaving =
            self.view.includes(&before, self.today) && !self.view.includes(after, self.today);
        if leaving && after.status == TaskMarker::Done && !self.view.matches_date(after, self.today)
        {
            self.completed.push((self.view, after.clone()));
        }
        let started = Instant::now();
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
        self.motion = Some(StatusMotion {
            started,
            before,
            leaving,
            collapsing: false,
            height,
        });
        cx.spawn(async move |this, cx| {
            Timer::after(if leaving {
                LEAVE_HOLD
            } else {
                STATUS_ANIMATION
            })
            .await;
            if leaving {
                this.update(cx, |app, cx| {
                    if let Some(motion) = &mut app.motion
                        && motion.started == started
                    {
                        motion.collapsing = true;
                        cx.notify();
                    }
                })
                .ok();
                Timer::after(LEAVE_ANIMATION).await;
            }
            this.update(cx, |app, cx| {
                if app
                    .motion
                    .as_ref()
                    .is_some_and(|motion| motion.started == started)
                {
                    app.motion = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_undo(&mut self, task: &Task, undo: StatusUndo, cx: &mut Context<Self>) {
        let shown = Instant::now();
        self.undo = Some(UndoStatus {
            shown,
            task: task.clone(),
            undo,
        });
        cx.spawn(async move |this, cx| {
            Timer::after(UNDO_TIMEOUT).await;
            this.update(cx, |app, cx| {
                if app.undo.as_ref().is_some_and(|undo| undo.shown == shown) {
                    app.undo = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn undo_status(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if let Some(UndoStatus { task, undo, .. }) = self.undo.take()
            && let Some(index) = self
                .tasks
                .iter()
                .position(|current| task.same_position(current))
        {
            self.motion = None;
            self.update_graph(Some((index, Change::Undo(Box::new(undo)))), cx);
        }
    }

    fn show_editor(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tasks.get(index).map(|task| task.id().clone()) else {
            return;
        };
        if self.busy() || self.editor.as_ref().is_some_and(|editor| editor.task == id) {
            return;
        }
        if self.save_editor(cx) {
            return;
        }
        let task = &self.tasks[index];
        let title = task.editable_text();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .rows(4)
                .soft_wrap(true)
                .default_value(title)
        });
        let mut subscriptions = vec![cx.subscribe_in(&input, window, |app, _, event, _, cx| {
            if matches!(event, InputEvent::Blur) {
                app.save_editor(cx);
            }
        })];
        let dates = [PlanningKind::Scheduled, PlanningKind::Deadline].map(|kind| {
            let day = self.tasks[index].date(kind);
            let picker = cx.new(|cx| {
                let mut picker = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
                picker.set_date(Date::Single(day), window, cx);
                picker
            });
            subscriptions.push(
                cx.subscribe_in(&picker, window, move |app, _, event, _, cx| {
                    if let DatePickerEvent::Change(Date::Single(day)) = event
                        && let Some(editor) = &app.editor
                        && let Some(index) = app.task_index(&editor.task)
                        && app.tasks[index].date(kind) != *day
                    {
                        app.update_graph(Some((index, Change::Planning(kind, *day))), cx);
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
        cx.notify();
    }

    fn save_editor(&mut self, cx: &mut Context<Self>) -> bool {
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

    fn task_index(&self, id: &TaskId) -> Option<usize> {
        self.tasks.iter().position(|task| task.id() == id)
    }

    fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_editor(cx) {
            if let Some(editor) = &mut self.editor {
                editor.close_after_save = true;
            }
            return;
        }
        self.editor = None;
        self.focus.focus(window);
        cx.notify();
    }

    fn editor_key_down(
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

    fn view_count(&self, view: View) -> usize {
        self.tasks
            .iter()
            .filter(|task| view.includes(task, self.today))
            .count()
    }

    fn status_views(&self) -> Vec<(View, usize)> {
        populated_statuses(|view| self.view_count(view))
    }

    fn switch_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.view = view;
        self.motion = None;
        self.show_completed = false;
        self.selected = None;
        self.list.reset(0);
        self.focus.focus(window);
        cx.notify();
    }

    fn toggle_completed(&mut self, cx: &mut Context<Self>) {
        let anchor = self
            .entries
            .iter()
            .position(|entry| matches!(entry, appearance::Entry::Completed(_)))
            .map(|index| index + 1);
        self.show_completed = !self.show_completed;
        self.list.reset(0);
        if let Some(item_ix) = anchor {
            self.external_anchor = Some((
                ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                },
                None,
            ));
        }
        cx.notify();
    }

    fn switch_language(&mut self, locale: Locale, cx: &mut Context<Self>) {
        self.locale = locale;
        gpui_component::set_locale(self.locale.code());
        self.error = self
            .locale
            .save()
            .err()
            .map(|error| self.locale.error("error-save-language", error));
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        let mode = if self.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        cx.notify();
    }

    fn toggle_density(&mut self, cx: &mut Context<Self>) {
        self.compact = !self.compact;
        cx.notify();
    }

    fn groups(&self) -> Vec<(Group, Vec<usize>)> {
        if self.terminal_view() {
            let mut groups = self.activity.groups(
                &self.tasks,
                self.tasks.iter().enumerate().filter_map(|(index, task)| {
                    self.view.includes(task, self.today).then_some(index)
                }),
            );
            if let Some(motion) = self.motion.as_ref().filter(|motion| motion.leaving)
                && let Some(index) = self
                    .tasks
                    .iter()
                    .position(|task| motion.before.same_position(task))
            {
                for (group, old_group) in self
                    .entries
                    .split(|entry| matches!(entry, appearance::Entry::Activity { .. }))
                    .skip(1)
                    .enumerate()
                {
                    if let Some(position) = old_group
                        .iter()
                        .position(|entry| entry.task_index() == Some(index))
                    {
                        if let Some(group) = groups.get_mut(group) {
                            group.insert(position.min(group.len()), index);
                        } else {
                            groups.push(vec![index]);
                        }
                        break;
                    }
                }
            }
            return groups
                .into_iter()
                .map(|tasks| (Group::Activity, tasks))
                .collect();
        }
        let mut positions = HashMap::new();
        let mut groups: Vec<(Group, Vec<usize>)> = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            let before = self
                .motion
                .as_ref()
                .filter(|motion| {
                    motion.before.same_position(task)
                        && self.view.includes(&motion.before, self.today)
                })
                .map(|motion| &motion.before);
            if before.is_none() && !self.view.includes(task, self.today) {
                continue;
            }
            let key = task_group(self.view, before.unwrap_or(task), self.today);
            let page = (key == Group::Page).then(|| task.page());
            let group = positions.entry((key, page)).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[*group].1.push(index);
        }
        if matches!(self.view, View::Today | View::Upcoming | View::Someday) {
            groups.sort_by_key(|(key, _)| *key);
        }
        groups
    }

    fn completed_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.tasks.iter().enumerate().filter_map(|(index, task)| {
            (task.status == TaskMarker::Done
                && !self
                    .motion
                    .as_ref()
                    .is_some_and(|motion| motion.leaving && motion.before.same_position(task))
                && (completed_in_view(self.view, task, self.today, self.activity.time(task))
                    || self
                        .completed
                        .iter()
                        .any(|(view, before)| *view == self.view && before.same_position(task))))
            .then_some(index)
        })
    }

    fn terminal_view(&self) -> bool {
        terminal_view(self.view)
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.editor.is_some() {
            if key.key == "escape" {
                self.close_editor(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if key.modifiers.control || key.modifiers.platform || key.modifiers.alt {
            return;
        }
        match key.key.as_str() {
            "t" => self.toggle_theme(window, cx),
            "d" => self.toggle_density(cx),
            key @ ("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "0") => {
                let digit = key.as_bytes()[0] - b'0';
                let index = if digit == 0 {
                    9
                } else {
                    usize::from(digit - 1)
                };
                let views = View::PLANNING
                    .into_iter()
                    .chain(self.status_views().into_iter().map(|(view, _)| view));
                if let Some(view) = views.into_iter().nth(index) {
                    self.switch_view(view, window, cx);
                }
            }
            key @ ("j" | "k" | "e" | "x" | "w") => {
                let rows = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(list_index, entry)| {
                        entry.task_index().map(|index| (index, list_index + 1))
                    })
                    .collect::<Vec<_>>();
                let Some(last) = rows.len().checked_sub(1) else {
                    return;
                };
                let selected = self.selected.as_ref().and_then(|selected| {
                    rows.iter()
                        .position(|(index, _)| self.tasks[*index].id() == selected)
                });
                let position = match (key, selected) {
                    ("j", Some(current)) => (current + 1).min(last),
                    ("k", Some(current)) => current.saturating_sub(1),
                    (_, Some(current)) => current,
                    _ => 0,
                };
                let index = rows[position].0;
                match key {
                    "j" | "k" => {
                        self.selected = Some(self.tasks[index].id().clone());
                        self.list.scroll_to_reveal_item(rows[position].1);
                        cx.notify();
                    }
                    "e" => self.show_editor(index, window, cx),
                    "x" => self.update_graph(Some((index, Change::Complete)), cx),
                    "w" => {
                        if let Some(next) = work_status(self.tasks[index].status) {
                            self.update_graph(Some((index, Change::Status(next))), cx);
                        }
                    }
                    _ => unreachable!(),
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Every task in the shared test page carries a durable id, so its identity survives reorders.
    fn durable_page(alpha: &str) -> String {
        format!(
            concat!(
                "- DOING {alpha}\n  id:: 61111111-1111-1111-1111-111111111111\n",
                "- DOING beta\n  id:: 62222222-2222-2222-2222-222222222222\n",
                "- DOING gamma\n  id:: 63333333-3333-3333-3333-333333333333\n",
            ),
            alpha = alpha
        )
    }

    fn reordered_page() -> String {
        concat!(
            "- DOING gamma\n  id:: 63333333-3333-3333-3333-333333333333\n",
            "- DOING alpha\n  id:: 61111111-1111-1111-1111-111111111111\n",
            "- DOING beta\n  id:: 62222222-2222-2222-2222-222222222222\n",
        )
        .to_owned()
    }

    /// Loads `source` into a temporary graph and opens it in the app, rendering once.
    fn open_graph<'a>(
        cx: &'a mut gpui::TestAppContext,
        source: &str,
    ) -> (
        tempfile::TempDir,
        Entity<TodoApp>,
        &'a mut gpui::VisualTestContext,
    ) {
        use gpui::{AppContext as _, point, size};

        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        std::fs::write(pages.join("Tasks.md"), source).unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let tasks = store.list(today, false).unwrap();
        cx.update(gpui_component::init);
        let window = cx.add_empty_window();
        let view = window.update(|window, cx| {
            cx.new(|cx| {
                let mut app = TodoApp::new(Locale::load(), window, cx);
                app.store = Some(store);
                app.tasks = tasks;
                app.today = today;
                app
            })
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        (graph, view, window)
    }

    /// Rewrites the page and pushes the reloaded tasks through the external-refresh path.
    fn refresh(
        graph: &std::path::Path,
        source: &str,
        view: &Entity<TodoApp>,
        window: &mut gpui::VisualTestContext,
    ) {
        use gpui::{point, size};

        std::fs::write(graph.join("pages/Tasks.md"), source).unwrap();
        window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let today = app.today;
                let tasks = app.store.as_mut().unwrap().list(today, true).unwrap();
                app.apply_external(tasks, today, cx);
            });
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
    }

    fn ids_by_title(
        window: &mut gpui::VisualTestContext,
        view: &Entity<TodoApp>,
    ) -> HashMap<String, TaskId> {
        window.update(|_, cx| {
            view.read(cx)
                .tasks
                .iter()
                .map(|task| (task.title.clone(), task.id().clone()))
                .collect()
        })
    }

    #[gpui::test]
    fn back_to_back_edits_both_take_effect(cx: &mut gpui::TestAppContext) {
        use logseq_graph::domain::TaskMarker;

        let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
        let ids = ids_by_title(window, &view);
        window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let alpha = app.task_index(&ids["alpha"]).unwrap();
                let beta = app.task_index(&ids["beta"]).unwrap();
                app.update_graph(Some((alpha, Change::Complete)), cx);
                // The first edit owns the store now; the second used to be dropped on the floor.
                app.update_graph(Some((beta, Change::Complete)), cx);
                assert!(app.busy());
                assert!(app.in_flight);
                assert_eq!(app.pending.len(), 1);
            });
        });
        window.run_until_parked();
        let statuses = window.update(|_, cx| {
            let app = view.read(cx);
            assert!(!app.in_flight);
            assert!(app.pending.is_empty());
            app.tasks
                .iter()
                .map(|task| (task.title.clone(), task.status))
                .collect::<HashMap<_, _>>()
        });
        assert_eq!(statuses["alpha"], TaskMarker::Done);
        assert_eq!(statuses["beta"], TaskMarker::Done);
        let page = std::fs::read_to_string(graph.path().join("pages/Tasks.md")).unwrap();
        assert!(
            page.contains("DONE alpha"),
            "page did not keep the first edit: {page}"
        );
        assert!(
            page.contains("DONE beta"),
            "page did not keep the second edit: {page}"
        );
    }

    #[gpui::test]
    fn an_edit_issued_during_a_refresh_still_lands(cx: &mut gpui::TestAppContext) {
        use logseq_graph::domain::TaskMarker;

        let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
        let ids = ids_by_title(window, &view);
        window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let alpha = app.task_index(&ids["alpha"]).unwrap();
                // A full reload from disk is in flight; the user's completion must still be queued.
                app.update_graph(None, cx);
                app.update_graph(Some((alpha, Change::Complete)), cx);
                assert!(app.busy());
                assert!(app.in_flight);
                assert_eq!(app.pending.len(), 1);
            });
        });
        window.run_until_parked();
        let (status, error) = window.update(|_, cx| {
            let app = view.read(cx);
            let status = app
                .tasks
                .iter()
                .find(|task| task.title == "alpha")
                .map(|task| task.status);
            assert!(!app.in_flight);
            assert!(app.pending.is_empty());
            (status, app.error.clone())
        });
        assert_eq!(status, Some(TaskMarker::Done));
        assert_eq!(error, None);
        let page = std::fs::read_to_string(graph.path().join("pages/Tasks.md")).unwrap();
        assert!(
            page.contains("DONE alpha"),
            "page did not keep the edit made during the refresh: {page}"
        );
    }

    #[gpui::test]
    fn selection_survives_a_refresh_that_reorders_tasks(cx: &mut gpui::TestAppContext) {
        let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
        let ids = ids_by_title(window, &view);
        window.simulate_keystrokes("j");
        window.simulate_keystrokes("j");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids["beta"].clone())
        );
        refresh(graph.path(), &reordered_page(), &view, window);
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids["beta"].clone())
        );
        // j/k continue from the selected task's new row: gamma, alpha, beta.
        window.simulate_keystrokes("k");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids["alpha"].clone())
        );
        window.simulate_keystrokes("j");
        window.simulate_keystrokes("j");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids["beta"].clone())
        );
    }

    #[gpui::test]
    fn the_editor_stays_bound_to_its_task_across_a_refresh(cx: &mut gpui::TestAppContext) {
        let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
        let ids = ids_by_title(window, &view);
        window.simulate_keystrokes("j");
        window.simulate_keystrokes("e");
        assert_eq!(
            window.update(|_, cx| view
                .read(cx)
                .editor
                .as_ref()
                .map(|editor| editor.task.clone())),
            Some(ids["alpha"].clone())
        );
        refresh(graph.path(), &reordered_page(), &view, window);
        let editing = window.update(|_, cx| {
            let app = view.read(cx);
            let editor = app.editor.as_ref()?;
            let index = app.task_index(&editor.task)?;
            Some((app.tasks[index].title.clone(), editor.task.clone()))
        });
        assert_eq!(editing, Some(("alpha".to_owned(), ids["alpha"].clone())));
    }

    #[gpui::test]
    fn an_external_title_change_keeps_the_unsaved_draft(cx: &mut gpui::TestAppContext) {
        let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
        window.simulate_keystrokes("j");
        window.simulate_keystrokes("e");
        window.update(|window, cx| {
            view.update(cx, |app, cx| {
                let editor = app.editor.as_ref().unwrap();
                editor
                    .input
                    .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
            });
        });
        refresh(
            graph.path(),
            &durable_page("alpha rewritten"),
            &view,
            window,
        );
        assert_eq!(
            window.update(|_, cx| view.read(cx).external_draft.clone()),
            Some("unsaved draft".to_owned())
        );
        assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
    }

    #[gpui::test]
    fn expanded_completed_rows_keep_their_content_height_at_the_bottom(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::{AppContext as _, ListOffset, point, px, size};

        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        let source = (0..200)
            .map(|index| {
                let title = if index == 20 {
                    "aspen rasa service".to_owned()
                } else {
                    format!("completed {index}")
                };
                format!(
                    "- DONE {title}\n  SCHEDULED: <2021-10-21 Thu>\n  :LOGBOOK:\n  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 10:00]\n  :END:\n"
                )
            })
            .collect::<String>();
        std::fs::write(pages.join("Completed.md"), source).unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let tasks = store.list(today, false).unwrap();
        cx.update(gpui_component::init);
        let window = cx.add_empty_window();
        let view = window.update(|window, cx| {
            cx.new(|cx| {
                let mut app = TodoApp::new(Locale::load(), window, cx);
                app.store = Some(store);
                app.tasks = tasks;
                app.today = today;
                app.show_completed = false;
                app
            })
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        window.update(|_, cx| {
            view.update(cx, |app, cx| app.toggle_completed(cx));
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        let ids = window.update(|_, cx| {
            let app = view.read(cx);
            app.entries
                .iter()
                .filter_map(|entry| entry.task_index())
                .map(|index| app.tasks[index].id().clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 200);
        window.simulate_keystrokes("j");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids[0].clone())
        );
        window.simulate_keystrokes("j");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids[1].clone())
        );
        window.simulate_keystrokes("k");
        assert_eq!(
            window.update(|_, cx| view.read(cx).selected.clone()),
            Some(ids[0].clone())
        );
        let count = window.update(|_, cx| view.read(cx).list.item_count());
        window.update(|_, cx| {
            view.read(cx).list.scroll_to(ListOffset {
                item_ix: count,
                offset_in_item: px(0.),
            });
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        let heights = window.update(|_, cx| {
            let list = &view.read(cx).list;
            (1..count)
                .filter_map(|index| list.bounds_for_item(index))
                .map(|bounds| bounds.size.height)
                .collect::<Vec<_>>()
        });
        assert!(!heights.is_empty());
        assert!(
            heights.iter().all(|height| *height <= px(200.)),
            "unexpected completed row heights: {heights:?}"
        );

        let selected = window.update(|window, cx| {
            let (index, id) = {
                let app = view.read(cx);
                let index = app
                    .entries
                    .iter()
                    .rev()
                    .find_map(|entry| entry.task_index())
                    .unwrap();
                (index, app.tasks[index].id().clone())
            };
            view.update(cx, |app, cx| {
                app.selected = Some(id.clone());
                app.show_editor(index, window, cx);
            });
            id
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        let heights = window.update(|_, cx| {
            let app = view.read(cx);
            (1..count)
                .filter_map(|index| app.list.bounds_for_item(index))
                .map(|bounds| bounds.size.height)
                .collect::<Vec<_>>()
        });
        assert_eq!(
            window.update(|_, cx| view
                .read(cx)
                .editor
                .as_ref()
                .map(|editor| editor.task.clone())),
            Some(selected.clone())
        );
        assert!(
            heights.iter().all(|height| *height <= px(200.)),
            "selected completed row heights: {heights:?}"
        );

        let tasks = window.update(|_, cx| view.read(cx).tasks.clone());
        window.update(|_, cx| {
            view.update(cx, |app, cx| app.apply_external(tasks, today, cx));
        });
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone()
        });
        let heights = window.update(|_, cx| {
            let list = &view.read(cx).list;
            (1..count)
                .filter_map(|index| list.bounds_for_item(index))
                .map(|bounds| bounds.size.height)
                .collect::<Vec<_>>()
        });
        assert!(
            heights.iter().all(|height| *height <= px(200.)),
            "completed row heights after external refresh: {heights:?}"
        );
    }
}
