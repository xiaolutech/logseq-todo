mod appearance;

use std::{collections::HashMap, path::PathBuf};

use chrono::{Local, NaiveDate};
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, ListAlignment, ListState, PathPromptOptions,
    Subscription, Window, prelude::*, px,
};
use gpui_component::{
    Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{Change, Task, TaskEditError, TaskStore, View, status_group};

use crate::locale::Locale;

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

struct Editor {
    task: usize,
    status: TaskMarker,
    input: Entity<InputState>,
    error: Option<String>,
    _subscription: Subscription,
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
            let mut store = TaskStore::open(&path)?;
            let tasks = store.list(today, false)?;
            Ok::<_, anyhow::Error>((store, tasks))
        });
        cx.spawn(async move |this, cx| {
            let result = operation.await;
            this.update(cx, |app, cx| {
                app.busy = false;
                match result {
                    Ok((store, tasks)) => {
                        app.root = Some(store.root().to_owned());
                        app.store = Some(store);
                        app.tasks = tasks;
                        app.view = View::Today;
                        app.today = today;
                    }
                    Err(error) => {
                        app.error = Some(app.locale.error(
                            "Could not open graph",
                            "无法打开图谱",
                            error,
                        ));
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
            prompt: Some(self.locale.tr("Open graph", "打开图谱").into()),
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
                    app.error = Some(app.locale.error(
                        "Could not open the folder picker. You can pass the graph folder on the command line",
                        "无法打开文件夹选择器。你可以通过命令行指定图谱文件夹",
                        error,
                    ));
                    cx.notify();
                }
                _ => {}
            }).ok();
        }).detach();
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
        self.editor = None;
        let today = Local::now().date_naive();
        let operation = cx.background_executor().spawn(async move {
            let editing = change.is_some();
            let error = change.and_then(|(task, change)| store.edit(&task, change).err());
            let tasks = store.list(today, !editing || error.is_some());
            (store, tasks, error)
        });
        cx.spawn(async move |this, cx| {
            let (store, tasks, edit_error) = operation.await;
            this.update(cx, |app, cx| {
                app.busy = false;
                app.store = Some(store);
                app.error = edit_error
                    .as_ref()
                    .map(|error| app.locale.edit_error(error));
                match tasks {
                    Ok(tasks) => {
                        app.today = today;
                        app.tasks = tasks;
                        if matches!(app.view, View::Status(_)) && app.view_count(app.view) == 0 {
                            app.view = View::Today;
                            app.selected = None;
                            app.list.reset(0);
                        }
                    }
                    Err(error) => {
                        let refresh =
                            app.locale
                                .error("Could not refresh tasks", "无法刷新任务", error);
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

    fn show_editor(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.editor.is_some() {
            return;
        }
        let task = &self.tasks[index];
        let title = task.title_text().to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        let subscription = cx.subscribe_in(&input, window, |app, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { secondary: false }) {
                app.save_editor(window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.error = None;
        self.editor = Some(Editor {
            task: index,
            status: status_group(task.status),
            input,
            error: None,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let title = editor.input.read(cx).value().to_string();
        if title.trim().is_empty() && !self.tasks[editor.task].title_text().is_empty() {
            editor.error = Some(self.locale.edit_error(&TaskEditError::InvalidTitle.into()));
            cx.notify();
            return;
        }
        let index = editor.task;
        let status = editor.status;
        self.close_editor(window, cx);
        self.update_graph(Some((index, Change::Details { title, status })), cx);
    }

    fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.focus.focus(window);
        cx.notify();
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
        self.selected = None;
        self.list.reset(0);
        self.focus.focus(window);
        cx.notify();
    }

    fn switch_language(&mut self, cx: &mut Context<Self>) {
        self.locale = self.locale.other();
        gpui_component::set_locale(self.locale.code());
        self.error = self.locale.save().err().map(|error| {
            self.locale.error(
                "Could not save language preference",
                "无法保存语言设置",
                error,
            )
        });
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

    fn task_title<'a>(&self, task: &'a Task) -> &'a str {
        if task.title_text().is_empty() {
            self.locale.tr("Untitled task", "未命名任务")
        } else {
            &task.title
        }
    }

    fn groups(&self) -> Vec<Vec<usize>> {
        let mut pages = HashMap::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            if !self.view.includes(task, self.today) {
                continue;
            }
            let group = pages.entry(task.page()).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[*group].push(index);
        }
        groups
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
                let views = [View::Today, View::Overdue, View::Upcoming]
                    .into_iter()
                    .chain(self.status_views().into_iter().map(|(view, _)| view));
                if let Some(view) = views.into_iter().nth(index) {
                    self.switch_view(view, window, cx);
                }
            }
            key @ ("j" | "k" | "e" | "x" | "s") => {
                let rows: Vec<_> = self
                    .groups()
                    .iter()
                    .enumerate()
                    .flat_map(|(group, tasks)| tasks.iter().map(move |task| (group, *task)))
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
                        self.selected = Some(selected);
                        self.list
                            .scroll_to_reveal_item(selected + rows[selected].0 + 1);
                        cx.notify();
                    }
                    "e" => self.show_editor(rows[current].1, window, cx),
                    "x" => {
                        let index = rows[current].1;
                        let task = &self.tasks[index];
                        if task.is_active() || task.status == TaskMarker::Done {
                            self.update_graph(Some((index, Change::Complete)), cx);
                        }
                    }
                    "s" => {
                        let index = rows[current].1;
                        let status = status_group(self.tasks[index].status);
                        let Some(position) =
                            STATUS_ORDER.iter().position(|&marker| marker == status)
                        else {
                            return;
                        };
                        let next = STATUS_ORDER[(position + 1) % STATUS_ORDER.len()];
                        self.update_graph(Some((index, Change::Status(next))), cx);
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
}
