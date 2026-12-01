mod activity;
mod appearance;
mod watch;

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use chrono::{DateTime, Datelike, Local, NaiveDate};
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
use logseq_todo::tasks::{Change, StatusUndo, Task, TaskStore, View};

use crate::locale::Locale;
use activity::Activity;

fn find_external_task(tasks: &[Task], previous: &Task) -> Option<usize> {
    if previous.durable() {
        return tasks.iter().position(|task| previous.same_position(task));
    }
    if let Some(index) = tasks
        .iter()
        .position(|task| previous.same_position(task) && previous.same_text(task))
    {
        return Some(index);
    }
    let mut matches = tasks.iter().enumerate().filter(|(_, task)| {
        !task.durable() && task.page() == previous.page() && previous.same_text(task)
    });
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

const STATUS_ORDER: [TaskMarker; 8] = [
    TaskMarker::Todo,
    TaskMarker::Doing,
    TaskMarker::Now,
    TaskMarker::Later,
    TaskMarker::Waiting,
    TaskMarker::InProgress,
    TaskMarker::Done,
    TaskMarker::Canceled,
];

fn populated_statuses(count: impl Fn(View) -> usize) -> Vec<(View, usize)> {
    STATUS_ORDER
        .into_iter()
        .map(View::Status)
        .map(|view| (view, count(view)))
        .filter(|&(_, count)| count > 0)
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum Group {
    Working,
    Today,
    Overdue,
    Date(NaiveDate),
    Month(NaiveDate),
    Page,
    Activity,
}

fn task_group(view: View, task: &Task, today: NaiveDate) -> Group {
    match view {
        View::Today if task.is_working() => Group::Working,
        View::Today if View::Overdue.matches_date(task, today) => Group::Overdue,
        View::Today => Group::Today,
        View::Upcoming => task.planning_date().map_or(Group::Page, Group::Date),
        View::Someday => task
            .planning_date()
            .and_then(|date| date.with_day(1))
            .map_or(Group::Page, Group::Month),
        _ => Group::Page,
    }
}

fn work_status(marker: TaskMarker) -> Option<TaskMarker> {
    Some(match marker {
        TaskMarker::Todo => TaskMarker::Doing,
        TaskMarker::Doing => TaskMarker::Todo,
        TaskMarker::Later => TaskMarker::Now,
        TaskMarker::Now => TaskMarker::Later,
        _ => return None,
    })
}

fn completed_in_view(view: View, task: &Task, today: NaiveDate, completed_at: Option<i64>) -> bool {
    if view == View::Today {
        completed_at
            .and_then(DateTime::from_timestamp_micros)
            .is_some_and(|time| time.with_timezone(&Local).date_naive() == today)
    } else {
        view.matches_date(task, today)
    }
}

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
    task: usize,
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
    busy: bool,
    error: Option<String>,
    editor: Option<Editor>,
    focus: FocusHandle,
    list: ListState,
    selected: Option<usize>,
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
    external_anchor: Option<(ListOffset, Option<(usize, bool)>)>,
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
            busy: false,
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

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.editor = None;
        self.selected = None;
        self.list.reset(0);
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
                app.busy = false;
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
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_graph(&mut self, cx: &mut Context<Self>) {
        if self.busy {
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

    fn update_graph(&mut self, change: Option<(usize, Change)>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let change =
            change.and_then(|(index, change)| Some((self.tasks.get(index)?.clone(), change)));
        let Some(mut store) = self.store.take() else {
            return;
        };
        self.busy = true;
        self.error = None;
        let today = Local::now().date_naive();
        let editor_task = self
            .editor
            .as_ref()
            .map(|editor| self.tasks[editor.task].clone());
        let editing = change.is_some();
        let operation = cx.background_executor().spawn(async move {
            let (edited, error) = match change {
                Some((task, change)) => match store.edit(&task, change) {
                    Ok(undo) => (Some((task, undo)), None),
                    Err(error) => (None, Some(error)),
                },
                None => (None, None),
            };
            let tasks = store.list(today, !editing || error.is_some());
            (store, tasks, edited, error)
        });
        cx.spawn(async move |this, cx| {
            let (store, tasks, edited, edit_error) = operation.await;
            this.update(cx, |app, cx| {
                app.busy = false;
                app.store = Some(store);
                app.error = edit_error
                    .as_ref()
                    .map(|error| app.locale.edit_error(error));
                match tasks {
                    Ok(tasks) if !editing => app.apply_external(tasks, today, cx),
                    Ok(tasks) => {
                        app.today = today;
                        app.sync_dates = true;
                        if let Some((before, undo)) = edited
                            && let Some(after) =
                                tasks.iter().find(|task| before.same_position(task))
                        {
                            if let Err(error) = app.activity.record(&before, after) {
                                app.error = Some(app.locale.error("error-record-activity", error));
                            }
                            if before.status != after.status {
                                app.animate_status(before, after, undo, cx);
                            } else if let Some(undo) = undo {
                                app.show_undo(after, undo, cx);
                            }
                        }
                        if let (Some(editor), Some(previous)) = (&mut app.editor, &editor_task) {
                            if let Some(index) = tasks.iter().position(|task| {
                                previous.activity_key() == task.activity_key()
                                    || (edit_error.is_none()
                                        && editing
                                        && previous.same_position(task))
                            }) {
                                editor.task = index;
                            } else {
                                app.editor = None;
                            }
                        }
                        app.tasks = tasks;
                        if edit_error.is_none()
                            && app.editor.as_ref().is_some_and(|editor| {
                                editor.close_after_save
                                    && editor.input.read(cx).value().trim()
                                        == app.tasks[editor.task].editable_text()
                            })
                        {
                            app.editor = None;
                        }
                    }
                    Err(error) => {
                        let refresh = app.locale.error("error-refresh", error);
                        app.error = Some(match app.error.take() {
                            Some(edit_error) => format!("{edit_error} {refresh}"),
                            None => refresh,
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn refresh_external(&mut self, changes: watch::FileChanges, cx: &mut Context<Self>) {
        let Some(mut store) = self.store.take() else {
            return;
        };
        self.busy = true;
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
                app.busy = false;
                app.store = Some(store);
                match tasks {
                    Ok(Some(tasks)) => app.apply_external(tasks, today, cx),
                    Ok(None) => {}
                    Err(error) => app.error = Some(app.locale.error("error-refresh", error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_external(&mut self, tasks: Vec<Task>, today: NaiveDate, cx: &mut Context<Self>) {
        let remap = |index: usize| {
            let previous = &self.tasks[index];
            find_external_task(&tasks, previous)
                .or_else(|| tasks.iter().position(|task| previous.same_position(task)))
        };
        let offset = self.list.logical_scroll_top();
        let anchor = offset
            .item_ix
            .checked_sub(1)
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| match *entry {
                appearance::Entry::Task { index, .. } => remap(index).map(|index| (index, false)),
                appearance::Entry::Section { first, .. } => remap(first).map(|index| (index, true)),
                _ => None,
            });
        let selected = self.selected.and_then(|selected| {
            self.entries.iter().find_map(|entry| match *entry {
                appearance::Entry::Task { index, ordinal } if ordinal == selected => remap(index),
                _ => None,
            })
        });
        if let Some(editor) = &mut self.editor {
            let previous = &self.tasks[editor.task];
            let index = find_external_task(&tasks, previous);
            let draft = editor.input.read(cx).value();
            let dirty = draft.trim() != previous.editable_text();
            let changed = index.is_none_or(|index| !previous.same_text(&tasks[index]));
            if dirty && changed {
                self.external_draft = Some(draft.to_string());
                self.editor = None;
            } else if let Some(index) = index {
                editor.task = index;
                self.sync_title = changed;
            } else {
                self.editor = None;
            }
        }
        self.tasks = tasks;
        self.today = today;
        self.sync_dates = true;
        self.external_anchor = Some((offset, anchor));
        self.selected = selected.and_then(|selected| {
            self.groups()
                .into_iter()
                .flat_map(|(_, indices)| indices)
                .position(|index| index == selected)
        });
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
        if self.busy {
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
        if self.busy
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.task == index)
        {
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
                        && app.tasks[editor.task].date(kind) != *day
                    {
                        app.update_graph(Some((editor.task, Change::Planning(kind, *day))), cx);
                    }
                }),
            );
            picker
        });
        self.error = None;
        self.editor = Some(Editor {
            task: index,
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
        let task = &self.tasks[editor.task];
        if title.trim() == task.editable_text() {
            return false;
        }
        let index = editor.task;
        self.update_graph(Some((index, Change::Title(title))), cx);
        true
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
        matches!(
            self.view,
            View::Status(TaskMarker::Done | TaskMarker::Canceled | TaskMarker::Cancelled)
        )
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
                let rows: Vec<_> = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(list_index, entry)| match *entry {
                        appearance::Entry::Task { index, ordinal } => {
                            Some((ordinal, index, list_index + 1))
                        }
                        _ => None,
                    })
                    .collect();
                let Some(last) = rows.len().checked_sub(1) else {
                    return;
                };
                let current = self.selected.unwrap_or(0).min(last);
                match key {
                    "j" | "k" => {
                        let selected = match (key, self.selected) {
                            ("j", Some(_)) => (current + 1).min(last),
                            ("k", Some(_)) => current.saturating_sub(1),
                            _ => 0,
                        };
                        self.selected = Some(rows[selected].0);
                        self.list.scroll_to_reveal_item(rows[selected].2);
                        cx.notify();
                    }
                    "e" => self.show_editor(rows[current].1, window, cx),
                    "x" => {
                        let index = rows[current].1;
                        self.update_graph(Some((index, Change::Complete)), cx);
                    }
                    "w" => {
                        let index = rows[current].1;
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
    use super::*;

    #[test]
    fn today_groups_put_working_first_and_overdue_last() {
        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        std::fs::write(
            pages.join("Studio.md"),
            include_str!("../fixtures/demo/pages/Studio.md"),
        )
        .unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let mut grouped = store
            .list(today, false)
            .unwrap()
            .into_iter()
            .filter(|task| View::Today.includes(task, today))
            .map(|task| (task_group(View::Today, &task, today), task.title))
            .collect::<Vec<_>>();
        grouped.sort_by_key(|(group, _)| *group);
        assert_eq!(
            grouped
                .iter()
                .map(|(group, title)| (*group, title.as_str()))
                .collect::<Vec<_>>(),
            [
                (Group::Working, "Review the onboarding copy"),
                (Group::Today, "Send the homepage mockups"),
                (Group::Today, "Water the studio plants"),
                (Group::Overdue, "Book a room for the design review"),
            ]
        );
    }

    #[test]
    fn sidebar_omits_zero_count_statuses() {
        let todo = View::Status(TaskMarker::Todo);
        let canceled = View::Status(TaskMarker::Canceled);
        assert_eq!(
            populated_statuses(|view| match view {
                view if view == todo => 3,
                view if view == canceled => 1,
                _ => 0,
            }),
            [(todo, 3), (canceled, 1)]
        );
        assert!(populated_statuses(|_| 0).is_empty());
    }

    #[test]
    fn today_completed_requires_a_completion_timestamp_from_today() {
        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        std::fs::write(
            pages.join("Completed.md"),
            concat!(
                "- DONE completed today\n",
                "  SCHEDULED: <2021-10-21 Thu>\n",
                "  :LOGBOOK:\n",
                "  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 09:00]\n",
                "  :END:\n",
                "- DONE completed yesterday\n",
                "  SCHEDULED: <2021-10-21 Thu>\n",
                "  :LOGBOOK:\n",
                "  * State \"DONE\" from \"TODO\" [2026-11-30 Mon 09:00]\n",
                "  :END:\n",
                "- DONE planned today without a completion time\n",
                "  SCHEDULED: <2026-12-01 Tue>\n",
            ),
        )
        .unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let tasks = store.list(today, false).unwrap();
        let activity = Activity::default();
        let visible = tasks
            .iter()
            .filter(|task| completed_in_view(View::Today, task, today, activity.time(task)))
            .map(|task| task.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(visible, ["completed today"]);
        let yesterday = tasks
            .iter()
            .find(|task| task.title == "completed yesterday")
            .unwrap();
        assert!(completed_in_view(View::Overdue, yesterday, today, None));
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
        window.simulate_keystrokes("j");
        assert_eq!(window.update(|_, cx| view.read(cx).selected), Some(0));
        window.simulate_keystrokes("j");
        assert_eq!(window.update(|_, cx| view.read(cx).selected), Some(1));
        window.simulate_keystrokes("k");
        assert_eq!(window.update(|_, cx| view.read(cx).selected), Some(0));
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
        let ordinals = window.update(|_, cx| {
            view.read(cx)
                .entries
                .iter()
                .filter_map(|entry| match *entry {
                    appearance::Entry::Task { ordinal, .. } => Some(ordinal),
                    _ => None,
                })
                .collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(ordinals.len(), 200);

        let selected = window.update(|window, cx| {
            let (index, ordinal) = view
                .read(cx)
                .entries
                .iter()
                .rev()
                .find_map(|entry| match *entry {
                    appearance::Entry::Task { index, ordinal } => Some((index, ordinal)),
                    _ => None,
                })
                .unwrap();
            view.update(cx, |app, cx| {
                app.selected = Some(ordinal);
                app.show_editor(index, window, cx);
            });
            index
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
            window.update(|_, cx| view.read(cx).editor.as_ref().map(|_| selected)),
            Some(selected)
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
