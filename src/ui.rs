use std::{ops::Range, path::PathBuf};

use chrono::{Local, NaiveDate};
use gpui::{
    Context, Div, Entity, FontWeight, PathPromptOptions, Stateful, Subscription, Window, div,
    prelude::*, px, rgb, uniform_list,
};
use gpui_component::input::{Input, InputEvent, InputState};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Change, Task, TaskStore, View, status_group};

use crate::locale::Locale;

const INK: u32 = 0x272522;
const MUTED: u32 = 0x6c6660;
const LINE: u32 = 0xede8e3;
const SURFACE: u32 = 0xfffdfb;
const WHITE: u32 = 0xffffff;
const RAIL: u32 = 0xf8f5f1;
const ACCENT: u32 = 0x9c3626;
const TINT: u32 = 0xf8e6df;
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

struct TextEditor {
    task: usize,
    input: Entity<InputState>,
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
    status_task: Option<usize>,
    text_editor: Option<TextEditor>,
}

impl TodoApp {
    pub fn new(locale: Locale) -> Self {
        Self {
            locale,
            store: None,
            root: None,
            tasks: Vec::new(),
            view: View::Today,
            today: Local::now().date_naive(),
            busy: false,
            error: None,
            status_task: None,
            text_editor: None,
        }
    }

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.status_task = None;
        self.text_editor = None;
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
        self.status_task = None;
        self.text_editor = None;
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

    fn show_status(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.text_editor = None;
        self.status_task = (self.status_task != Some(index)).then_some(index);
        cx.notify();
    }

    fn show_text_editor(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let title = self.tasks[index].title_text().to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        let subscription = cx.subscribe(&input, |app, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { secondary: false }) {
                app.save_text(cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.status_task = None;
        self.error = None;
        self.text_editor = Some(TextEditor {
            task: index,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn save_text(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.text_editor else {
            return;
        };
        let text = editor.input.read(cx).value();
        if text.trim().is_empty() {
            self.error = Some(
                self.locale
                    .tr(
                        "Enter one non-empty line of task text.",
                        "请输入一行非空的任务内容。",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        self.update_graph(Some((editor.task, Change::Text(text.to_string()))), cx);
    }

    fn cancel_text(&mut self, cx: &mut Context<Self>) {
        self.text_editor = None;
        self.error = None;
        cx.notify();
    }

    fn view_count(&self, view: View) -> usize {
        self.tasks
            .iter()
            .filter(|task| view.includes(task, self.today))
            .count()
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

    fn task_title<'a>(&self, task: &'a Task) -> &'a str {
        if task.title_text().is_empty() {
            self.locale.tr("Untitled task", "未命名任务")
        } else {
            &task.title
        }
    }

    fn nav(&self, view: View, count: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.view == view;
        let (icon, tone) = match view {
            View::Today => ("◉", ACCENT),
            View::Overdue => ("◷", ACCENT),
            View::Upcoming => ("▦", 0x44765f),
            View::Status(marker) => ("•", status_color(marker)),
        };
        div()
            .id(view.label())
            .flex()
            .items_center()
            .h_8()
            .gap_2()
            .px_2()
            .rounded_md()
            .bg(rgb(if selected { TINT } else { RAIL }))
            .hover(move |style| style.bg(rgb(if selected { TINT } else { LINE })))
            .cursor_pointer()
            .text_sm()
            .text_color(rgb(if selected { ACCENT } else { INK }))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.view = view;
                app.status_task = None;
                app.text_editor = None;
                cx.notify();
            }))
            .child(div().w_5().text_center().text_color(rgb(tone)).child(icon))
            .child(div().flex_1().child(self.locale.view(view)))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(if selected { ACCENT } else { MUTED }))
                    .child(count.to_string()),
            )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let status_views = populated_statuses(|view| self.view_count(view));
        div()
            .w(px(228.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(LINE))
            .px_4()
            .child(
                div()
                    .h(px(80.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size_8()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .bg(rgb(ACCENT))
                            .text_color(rgb(WHITE))
                            .text_lg()
                            .child("✓"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Logseq Todo"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(lang.tr("Graph workspace", "图谱工作区")),
                            ),
                    ),
            )
            .child(
                div()
                    .id("nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_label(lang.tr("PLANNING", "计划")))
                            .children(
                                [View::Today, View::Overdue, View::Upcoming]
                                    .map(|view| self.nav(view, self.view_count(view), cx)),
                            )
                            .when(!status_views.is_empty(), |el| {
                                el.child(
                                    div()
                                        .mt_4()
                                        .child(section_label(lang.tr("BY STATUS", "按状态"))),
                                )
                                .children(
                                    status_views
                                        .into_iter()
                                        .map(|(view, count)| self.nav(view, count, cx)),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .py_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_sm().truncate().text_color(rgb(MUTED)).child(
                        self.root.as_ref().map_or_else(
                            || lang.tr("No graph selected", "未选择图谱").to_owned(),
                            |root| {
                                root.file_name()
                                    .unwrap_or(root.as_os_str())
                                    .to_string_lossy()
                                    .into_owned()
                            },
                        ),
                    ))
                    .child(
                        button("open-graph", lang.tr("Open graph…", "打开图谱…"))
                            .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                    )
                    .child(
                        button(
                            "switch-language",
                            lang.tr("语言：简体中文", "Language: English"),
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.switch_language(cx))),
                    ),
            )
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let task = &self.tasks[index];
        let done = task.status == TaskMarker::Done;
        let tone = task.priority().map_or(0xa49b91, priority_color);
        div()
            .id(("task", index))
            .h(px(88.))
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .id("complete")
                    .size(px(21.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if done { 0x44765f } else { tone }))
                    .bg(rgb(if done { 0x44765f } else { SURFACE }))
                    .text_color(rgb(WHITE))
                    .text_xs()
                    .when(done, |el| el.child("✓"))
                    .when(task.is_active() || done, |el| {
                        el.cursor_pointer()
                            .hover(|style| style.bg(rgb(TINT)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.update_graph(Some((index, Change::Complete)), cx)
                            }))
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.row_title(index, cx))
                    .child(
                        div().min_w_0().flex().items_center().gap_2().child(
                            chip(
                                "status",
                                self.locale.status(task.status),
                                status_color(task.status),
                                RAIL,
                            )
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(TINT)))
                            .on_click(cx.listener(move |app, _, _, cx| app.show_status(index, cx))),
                        ),
                    )
                    .child(self.block_context(task)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .children(
                        task.priority()
                            .map(|priority| chip("priority", priority.as_str(), tone, RAIL)),
                    )
                    .children(
                        [PlanningKind::Scheduled, PlanningKind::Deadline]
                            .into_iter()
                            .filter_map(|kind| {
                                let date = task.date(kind)?;
                                let (id, prefix) = match kind {
                                    PlanningKind::Scheduled => {
                                        ("scheduled", self.locale.tr("S", "计划"))
                                    }
                                    PlanningKind::Deadline => {
                                        ("deadline", self.locale.tr("D", "截止"))
                                    }
                                };
                                let overdue = task.is_active() && date < self.today;
                                Some(chip(
                                    id,
                                    format!("{prefix} {}", self.locale.date(date, false)),
                                    if overdue { ACCENT } else { MUTED },
                                    if overdue { TINT } else { RAIL },
                                ))
                            }),
                    ),
            )
    }

    fn block_context(&self, task: &Task) -> Div {
        let location = self.locale.tr("Block", "块");
        let page = task
            .journal_date()
            .map_or_else(|| task.page().to_owned(), |date| self.locale.journal(date));
        let trail = std::iter::once(page.as_str())
            .chain(task.ancestors().iter().map(|title| {
                if title.is_empty() {
                    self.locale.tr("Untitled block", "未命名块")
                } else {
                    title
                }
            }))
            .collect::<Vec<_>>()
            .join(" › ");
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .text_xs()
            .text_color(rgb(MUTED))
            .child(div().min_w_0().truncate().child(trail))
            .child(
                div()
                    .flex_shrink_0()
                    .child(format!("· {location} #{}", task.block_position())),
            )
    }

    fn row_title(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let task = &self.tasks[index];
        if let Some(editor) = self
            .text_editor
            .as_ref()
            .filter(|editor| editor.task == index)
        {
            return div()
                .id("edit-task-text")
                .flex()
                .items_center()
                .gap_1()
                .capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        app.cancel_text(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(div().flex_1().min_w_0().child(Input::new(&editor.input)))
                .child(
                    button("save-text", self.locale.tr("Save", "保存"))
                        .on_click(cx.listener(|app, _, _, cx| app.save_text(cx))),
                )
                .child(
                    button("cancel-text", self.locale.tr("Cancel", "取消"))
                        .on_click(cx.listener(|app, _, _, cx| app.cancel_text(cx))),
                );
        }
        div()
            .id("task-title")
            .font_weight(FontWeight::MEDIUM)
            .truncate()
            .when(!task.is_active(), |el| el.text_color(rgb(MUTED)))
            .when(task.status == TaskMarker::Done, |el| el.line_through())
            .when(!self.busy, |el| {
                el.cursor_pointer()
                    .hover(|style| style.text_color(rgb(ACCENT)))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.show_text_editor(index, window, cx)
                    }))
            })
            .child(self.task_title(task).to_owned())
    }

    fn status_picker(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let task = &self.tasks[index];
        div()
            .id("status-picker")
            .w(px(268.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(WHITE))
            .border_l_1()
            .border_color(rgb(LINE))
            .p_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.locale.tr("Change status", "更改状态")),
                    )
                    .child(
                        button("close-status-picker", self.locale.tr("Close", "关闭")).on_click(
                            cx.listener(|app, _, _, cx| {
                                app.status_task = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_3()
                    .mb_5()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(self.task_title(task).to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(STATUS_ORDER.map(|marker| {
                        chip(
                            marker.as_str(),
                            self.locale.status(marker),
                            status_color(marker),
                            if status_group(task.status) == marker {
                                TINT
                            } else {
                                RAIL
                            },
                        )
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(TINT)))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.update_graph(Some((index, Change::Status(marker))), cx)
                        }))
                    })),
            )
    }
}

impl Render for TodoApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view;
        let lang = self.locale;
        let matching: Vec<_> = self
            .tasks
            .iter()
            .enumerate()
            .filter_map(|(index, task)| view.includes(task, self.today).then_some(index))
            .collect();
        let summary = match view {
            View::Today => lang.date(self.today, true),
            View::Overdue => lang
                .tr(
                    "Past scheduled dates and deadlines",
                    "已过计划日期或截止日期的任务",
                )
                .into(),
            View::Upcoming => lang
                .tr(
                    "Future scheduled dates and deadlines",
                    "计划日期或截止日期在未来的任务",
                )
                .into(),
            View::Status(_) => lang
                .tr("Tasks with this Logseq status", "处于此 Logseq 状态的任务")
                .into(),
        };
        let heading = div()
            .flex()
            .items_start()
            .justify_between()
            .gap_3()
            .pb_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_3xl()
                            .font_weight(FontWeight::BOLD)
                            .child(lang.view(view)),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(summary)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.busy, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(lang.tr("Working…", "处理中…")),
                        )
                    })
                    .when(self.root.is_some(), |el| {
                        el.child(
                            button("refresh", lang.tr("Refresh", "刷新"))
                                .on_click(cx.listener(|app, _, _, cx| app.update_graph(None, cx))),
                        )
                    }),
            );
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px_7()
            .pt_8()
            .pb_5()
            .child(heading)
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .mb_4()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(TINT))
                        .text_color(rgb(ACCENT))
                        .text_sm()
                        .child(error),
                )
            })
            .when(self.root.is_none(), |el| {
                el.child(empty(
                    lang.tr("Open a Logseq graph", "打开 Logseq 图谱"),
                    lang.tr(
                        "Choose your graph folder to see and manage its tasks.",
                        "选择图谱文件夹以查看和管理任务。",
                    ),
                ))
                .child(
                    div().mt_4().child(
                        button(
                            "open-first",
                            lang.tr("Choose graph folder…", "选择图谱文件夹…"),
                        )
                        .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                    ),
                )
            })
            .when(self.root.is_some() && matching.is_empty(), |el| {
                el.child(empty(
                    lang.tr("Nothing here yet", "暂无任务"),
                    lang.tr(
                        "Tasks that match this view will appear here.",
                        "符合当前视图条件的任务将显示在这里。",
                    ),
                ))
            })
            .when(!matching.is_empty(), |el| {
                let total = matching.len();
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .pb_3()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(MUTED))
                                .child(lang.count(total)),
                        )
                        .child(div().flex_1().h(px(1.)).bg(rgb(LINE))),
                )
                .child(
                    uniform_list(
                        gpui::SharedString::from(format!("task-list-{}", view.label())),
                        total,
                        cx.processor(move |app, range: Range<usize>, _, cx| {
                            range
                                .map(|row| app.row(matching[row], cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h_0(),
                )
            });
        div()
            .size_full()
            .flex()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .child(self.sidebar(cx))
            .child(body)
            .when_some(self.status_task, |el, index| {
                el.child(self.status_picker(index, cx))
            })
    }
}

fn section_label(label: &'static str) -> Div {
    div()
        .px_2()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(MUTED))
        .child(label)
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .h_8()
        .rounded_md()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(WHITE))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|style| style.bg(rgb(TINT)))
        .child(label)
}

fn chip(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    color: u32,
    background: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .justify_center()
        .items_center()
        .h_6()
        .px_2()
        .rounded_md()
        .bg(rgb(background))
        .text_color(rgb(color))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
}

fn empty(title: &'static str, description: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_5()
        .rounded_md()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(WHITE))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().text_sm().text_color(rgb(MUTED)).child(description))
}

fn priority_color(priority: Priority) -> u32 {
    match priority {
        Priority::A => 0xa73731,
        Priority::B => 0x985017,
        Priority::C => 0x315d92,
    }
}

fn status_color(status: TaskMarker) -> u32 {
    match status {
        TaskMarker::Doing | TaskMarker::InProgress | TaskMarker::Now => 0x315d92,
        TaskMarker::Done => 0x44765f,
        TaskMarker::Wait | TaskMarker::Waiting => 0x985017,
        _ => MUTED,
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
