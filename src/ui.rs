use std::{ops::Range, path::PathBuf};

use chrono::{Datelike, Days, Local, Months, NaiveDate};
use gpui::{
    Context, Div, FontWeight, PathPromptOptions, Stateful, Window, div, prelude::*, px, rgb,
    uniform_list,
};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Change, Task, TaskStore, View};

const INK: u32 = 0x272522;
const MUTED: u32 = 0x6c6660;
const LINE: u32 = 0xede8e3;
const SURFACE: u32 = 0xfffdfb;
const WHITE: u32 = 0xffffff;
const RAIL: u32 = 0xf8f5f1;
const ACCENT: u32 = 0x9c3626;
const TINT: u32 = 0xf8e6df;
const STATUS_ORDER: [TaskMarker; 10] = [
    TaskMarker::Todo,
    TaskMarker::Doing,
    TaskMarker::Now,
    TaskMarker::Later,
    TaskMarker::Waiting,
    TaskMarker::Wait,
    TaskMarker::InProgress,
    TaskMarker::Done,
    TaskMarker::Canceled,
    TaskMarker::Cancelled,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Status,
    Priority,
    Date(PlanningKind),
}

struct Editor {
    task: usize,
    field: Field,
    month: NaiveDate,
}

pub struct TodoApp {
    store: Option<TaskStore>,
    root: Option<PathBuf>,
    tasks: Vec<Task>,
    view: View,
    today: NaiveDate,
    busy: bool,
    error: Option<String>,
    editor: Option<Editor>,
}

impl TodoApp {
    pub fn new() -> Self {
        Self {
            store: None,
            root: None,
            tasks: Vec::new(),
            view: View::Today,
            today: Local::now().date_naive(),
            busy: false,
            error: None,
            editor: None,
        }
    }

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.editor = None;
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
                    Err(error) => app.error = Some(format!("{error:#}")),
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
            prompt: Some("Open graph".into()),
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
                    app.error = Some(format!(
                        "Could not open the folder picker: {error}. You can pass the graph folder on the command line."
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
                app.error = edit_error.as_ref().map(|error| format!("{error:#}"));
                match tasks {
                    Ok(tasks) => {
                        app.today = today;
                        app.tasks = tasks;
                    }
                    Err(error) => {
                        let refresh = format!("Could not refresh tasks: {error:#}");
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

    fn show_editor(&mut self, index: usize, field: Field, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|edit| edit.task == index && edit.field == field)
        {
            self.editor = None;
        } else {
            let initial = match field {
                Field::Date(kind) => self.tasks[index].date(kind).unwrap_or(self.today),
                _ => self.today,
            };
            self.editor = Some(Editor {
                task: index,
                field,
                month: initial.with_day(1).unwrap_or(initial),
            });
        }
        cx.notify();
    }

    fn nav(&self, view: View, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = self
            .tasks
            .iter()
            .filter(|task| view.includes(task, self.today))
            .count();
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
                app.editor = None;
                cx.notify();
            }))
            .child(div().w_5().text_center().text_color(rgb(tone)).child(icon))
            .child(div().flex_1().child(view.label()))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(if selected { ACCENT } else { MUTED }))
                    .child(count.to_string()),
            )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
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
                                    .child("Graph workspace"),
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
                            .child(section_label("PLANNING"))
                            .children(
                                [View::Today, View::Overdue, View::Upcoming]
                                    .map(|view| self.nav(view, cx)),
                            )
                            .child(div().mt_4().child(section_label("BY STATUS")))
                            .children(
                                STATUS_ORDER.map(|marker| self.nav(View::Status(marker), cx)),
                            ),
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
                            || "No graph selected".to_owned(),
                            |root| {
                                root.file_name()
                                    .unwrap_or(root.as_os_str())
                                    .to_string_lossy()
                                    .into_owned()
                            },
                        ),
                    ))
                    .child(
                        button("open-graph", "Open graph…")
                            .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                    ),
            )
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let task = &self.tasks[index];
        let done = task.status == TaskMarker::Done;
        let tone = task.priority().map_or(0xa49b91, priority_color);
        let mut row = div()
            .id(("task", index))
            .h(px(76.))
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
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(!task.is_active(), |el| el.text_color(rgb(MUTED)))
                            .when(done, |el| el.line_through())
                            .child(task.title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                chip(
                                    "status",
                                    task.status.as_str(),
                                    status_color(task.status),
                                    RAIL,
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| app.show_editor(index, Field::Status, cx),
                                )),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(task.page().to_owned()),
                            ),
                    ),
            );

        row = row.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .child(
                    chip(
                        "priority",
                        task.priority().map_or("Priority", Priority::as_str),
                        tone,
                        RAIL,
                    )
                    .on_click(
                        cx.listener(move |app, _, _, cx| {
                            app.show_editor(index, Field::Priority, cx)
                        }),
                    ),
                )
                .children(
                    [PlanningKind::Scheduled, PlanningKind::Deadline].map(|kind| {
                        let date = task.date(kind);
                        let label = date.map_or_else(
                            || date_label(kind).to_owned(),
                            |date| {
                                format!(
                                    "{} {}",
                                    match kind {
                                        PlanningKind::Scheduled => "S",
                                        PlanningKind::Deadline => "D",
                                    },
                                    date.format("%b %-d")
                                )
                            },
                        );
                        let overdue = task.is_active() && date.is_some_and(|day| day < self.today);
                        chip(
                            date_label(kind),
                            label,
                            if overdue { ACCENT } else { MUTED },
                            if overdue { TINT } else { RAIL },
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.show_editor(index, Field::Date(kind), cx)
                        }))
                    }),
                ),
        );
        row
    }

    fn editor(&self, editor: &Editor, cx: &mut Context<Self>) -> Stateful<Div> {
        let index = editor.task;
        let task = &self.tasks[index];
        let editor_title = match editor.field {
            Field::Status => "Change status",
            Field::Priority => "Set priority",
            Field::Date(kind) => date_label(kind),
        };
        let content = match editor.field {
            Field::Status => {
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(STATUS_ORDER.map(|marker| {
                        chip(
                            marker.as_str(),
                            marker.as_str(),
                            status_color(marker),
                            if task.status == marker { TINT } else { RAIL },
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.update_graph(Some((index, Change::Status(marker))), cx)
                        }))
                    }))
            }
            Field::Priority => div().flex().flex_col().gap_2().children(
                [
                    (Some(Priority::A), "A · High"),
                    (Some(Priority::B), "B · Medium"),
                    (Some(Priority::C), "C · Low"),
                    (None, "No priority"),
                ]
                .map(|(priority, label)| {
                    chip(
                        label,
                        label,
                        priority.map_or(MUTED, priority_color),
                        if task.priority() == priority {
                            TINT
                        } else {
                            RAIL
                        },
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.update_graph(Some((index, Change::Priority(priority))), cx)
                    }))
                }),
            ),
            Field::Date(kind) => self.calendar(editor, kind, cx),
        };
        div()
            .id("editor")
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
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(editor_title))
                    .child(button("close-editor", "Close").on_click(cx.listener(
                        |app, _, _, cx| {
                            app.editor = None;
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .mt_3()
                    .mb_5()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(task.title.clone()),
            )
            .child(content)
    }

    fn calendar(&self, editor: &Editor, kind: PlanningKind, cx: &mut Context<Self>) -> Div {
        let index = editor.task;
        let month = editor.month;
        let selected = self.tasks[index].date(kind);
        let choose = |day| {
            cx.listener(move |app, _, _, cx| {
                app.update_graph(Some((index, Change::Date(kind, day))), cx)
            })
        };
        let first = month.weekday().num_days_from_monday();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("set-today", "Today").on_click(choose(self.today)))
                    .children(
                        self.today
                            .succ_opt()
                            .map(|day| button("set-tomorrow", "Tomorrow").on_click(choose(day))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        button("previous-month", "‹").on_click(cx.listener(|app, _, _, cx| {
                            if let Some(editor) = &mut app.editor {
                                editor.month = editor
                                    .month
                                    .checked_sub_months(Months::new(1))
                                    .filter(|date| date.year() >= 0)
                                    .unwrap_or(editor.month);
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(month.format("%B %Y").to_string()),
                    )
                    .child(
                        button("next-month", "›").on_click(cx.listener(|app, _, _, cx| {
                            if let Some(editor) = &mut app.editor {
                                editor.month = editor
                                    .month
                                    .checked_add_months(Months::new(1))
                                    .filter(|date| date.year() <= 9999)
                                    .unwrap_or(editor.month);
                                cx.notify();
                            }
                        })),
                    ),
            )
            .child(
                week().children(
                    ["M", "T", "W", "T", "F", "S", "S"]
                        .map(|label| day_cell().text_color(rgb(MUTED)).child(label)),
                ),
            )
            .children((0..6).map(|row| {
                week().children((0..7).map(|column| {
                    let slot: u32 = row * 7 + column;
                    let day = slot
                        .checked_sub(first)
                        .and_then(|offset| month.checked_add_days(Days::new(u64::from(offset))))
                        .filter(|day| day.month() == month.month());
                    day_cell()
                        .id(("calendar-day", slot as usize))
                        .when_some(day, |el, day| {
                            el.bg(rgb(if Some(day) == selected { TINT } else { WHITE }))
                                .hover(|style| style.bg(rgb(TINT)))
                                .cursor_pointer()
                                .on_click(choose(day))
                                .child(day.day().to_string())
                        })
                }))
            }))
    }
}

impl Render for TodoApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view;
        let matching: Vec<_> = self
            .tasks
            .iter()
            .enumerate()
            .filter_map(|(index, task)| view.includes(task, self.today).then_some(index))
            .collect();
        let summary = match view {
            View::Today => self.today.format("%A, %B %-d").to_string(),
            View::Overdue => "Past scheduled dates and deadlines".into(),
            View::Upcoming => "Future scheduled dates and deadlines".into(),
            View::Status(_) => "Tasks with this Logseq status".into(),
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
                            .child(view.label()),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(summary)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.busy, |el| {
                        el.child(div().text_xs().text_color(rgb(MUTED)).child("Working…"))
                    })
                    .when(self.root.is_some(), |el| {
                        el.child(
                            button("refresh", "Refresh")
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
                    "Open a Logseq graph",
                    "Choose your graph folder to see and manage its tasks.",
                ))
                .child(
                    div().mt_4().child(
                        button("open-first", "Choose graph folder…")
                            .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                    ),
                )
            })
            .when(self.root.is_some() && matching.is_empty(), |el| {
                el.child(empty(
                    "Nothing here yet",
                    "Tasks that match this view will appear here.",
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
                                .child(format!(
                                    "{total} {}",
                                    if total == 1 { "TASK" } else { "TASKS" }
                                )),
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
            .when_some(self.editor.as_ref(), |el, editor| {
                el.child(self.editor(editor, cx))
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
        .cursor_pointer()
        .hover(|style| style.bg(rgb(TINT)))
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

fn week() -> Div {
    div().flex().justify_between()
}

fn day_cell() -> Div {
    div()
        .size_8()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_xs()
}

fn date_label(kind: PlanningKind) -> &'static str {
    match kind {
        PlanningKind::Scheduled => "Schedule",
        PlanningKind::Deadline => "Deadline",
    }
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
