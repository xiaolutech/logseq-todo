use std::ops::Range;

use chrono::{DateTime, Datelike, Days, Local};
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Div, FontWeight, HighlightStyle, Render,
    Stateful, StyledText, WeakEntity, Window, div, list, prelude::*, px, relative, rgb,
};
use gpui_component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DateRangePreset},
    input::Input,
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::document::{extract_page_refs, extract_tags};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Change, Task, View, status_group};

use super::{Editor, LEAVE_ANIMATION, STATUS_ANIMATION, STATUS_ORDER, TodoApp, work_status};

#[derive(Clone, Copy)]
struct Palette {
    canvas: u32,
    rail: u32,
    panel: u32,
    line: u32,
    ink: u32,
    muted: u32,
    faint: u32,
    hover: u32,
    selected: u32,
    blue: u32,
    blue_tint: u32,
    red: u32,
    red_tint: u32,
    green: u32,
    amber: u32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                canvas: 0x1b1d21,
                rail: 0x202227,
                panel: 0x272a30,
                line: 0x393c43,
                ink: 0xf2f0e9,
                muted: 0xb2b3b6,
                faint: 0x8a8d93,
                hover: 0x292c33,
                selected: 0x313742,
                blue: 0x92b8ff,
                blue_tint: 0x283a59,
                red: 0xff948b,
                red_tint: 0x492e30,
                green: 0x86caab,
                amber: 0xeab273,
            }
        } else {
            Self {
                canvas: 0xfaf9f5,
                rail: 0xf3f2ed,
                panel: 0xfffefa,
                line: 0xe4e2da,
                ink: 0x232521,
                muted: 0x666760,
                faint: 0x81827a,
                hover: 0xf0efe8,
                selected: 0xe7e6df,
                blue: 0x315fa5,
                blue_tint: 0xe5edfa,
                red: 0xa6332e,
                red_tint: 0xf9e6e2,
                green: 0x316d57,
                amber: 0xa45c17,
            }
        }
    }

    fn priority(self, priority: Priority) -> u32 {
        match priority {
            Priority::A => self.red,
            Priority::B => self.amber,
            Priority::C => self.blue,
        }
    }

    fn status(self, status: TaskMarker) -> u32 {
        match status {
            TaskMarker::Doing | TaskMarker::InProgress | TaskMarker::Now => self.blue,
            TaskMarker::Done => self.green,
            TaskMarker::Wait | TaskMarker::Waiting => self.amber,
            _ => self.faint,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Page {
        first: usize,
        count: usize,
        gap: bool,
    },
    Activity {
        known: bool,
        gap: bool,
    },
    Task {
        index: usize,
        ordinal: usize,
    },
    Completed(usize),
}

impl Entry {
    pub(super) fn task_index(self) -> Option<usize> {
        match self {
            Self::Task { index, .. } => Some(index),
            _ => None,
        }
    }
}

impl TodoApp {
    fn nav(&self, view: View, count: usize, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.view == view;
        let (icon, tone) = match view {
            View::Today => ("⌂", p.blue),
            View::Overdue => ("◷", p.red),
            View::Upcoming => ("▦", p.blue),
            View::Status(marker) => ("•", p.status(marker)),
        };
        div()
            .id(view.label())
            .h(px(30.))
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_md()
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| app.switch_view(view, window, cx)))
            .child(
                div()
                    .w(px(14.))
                    .text_center()
                    .text_color(rgb(tone))
                    .child(icon),
            )
            .child(
                div()
                    .flex_1()
                    .when(matches!(view, View::Status(_)), |el| {
                        el.font_family("monospace").text_xs()
                    })
                    .child(self.locale.view(view)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(count.to_string()),
            )
    }

    fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let statuses = self.status_views();
        let path = self.root.as_ref().map_or_else(
            || lang.tr("No graph", "未选择图谱").to_owned(),
            |root| {
                let home = directories::BaseDirs::new();
                home.as_ref()
                    .and_then(|base| root.strip_prefix(base.home_dir()).ok())
                    .map_or_else(
                        || root.display().to_string(),
                        |path| format!("~/{}", path.display()),
                    )
            },
        );
        div()
            .w(px(188.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.line))
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(42.))
                    .gap_2()
                    .px_1()
                    .child(
                        div()
                            .size(px(21.))
                            .rounded_md()
                            .bg(rgb(0x3765ab))
                            .text_color(rgb(0xffffff))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("✓"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Logseq Todo"),
                            )
                            .child(
                                div()
                                    .id("open-graph")
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(rgb(p.muted))
                                    .cursor_pointer()
                                    .child(div().flex_1().min_w_0().truncate().child(path))
                                    .child("▾")
                                    .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                            ),
                    )
                    .child(self.settings(cx)),
            )
            .child(
                div()
                    .id("sidebar-views")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .mt_2()
                    .children(
                        [View::Today, View::Overdue, View::Upcoming]
                            .map(|view| self.nav(view, self.view_count(view), p, cx)),
                    )
                    .when(!statuses.is_empty(), |el| {
                        el.child(
                            div()
                                .mt_5()
                                .mb_1()
                                .px_2()
                                .text_xs()
                                .text_color(rgb(p.faint))
                                .child(lang.tr("BY STATUS", "按状态")),
                        )
                        .children(
                            statuses
                                .into_iter()
                                .map(|(view, count)| self.nav(view, count, p, cx)),
                        )
                    }),
            )
            .child(
                div()
                    .px_1()
                    .pt_2()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(div().mb_1().child(lang.tr("⌨ Shortcuts", "⌨ 快捷键")))
                    .children(
                        [
                            ("j / k", lang.tr("Move", "移动")),
                            ("x", lang.tr("Complete", "完成")),
                            ("w", lang.tr("Start / pause", "开始 / 暂停")),
                            ("e", lang.tr("Edit", "编辑")),
                            ("1–0", lang.tr("Switch view", "切换视图")),
                            ("t / d", lang.tr("Theme / density", "主题 / 密度")),
                        ]
                        .map(|(key, text)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().min_w(px(33.)).font_family("monospace").child(key))
                                .child(text)
                        }),
                    ),
            )
    }

    fn settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let dark = self.dark;
        let this = cx.weak_entity();
        Button::new("settings")
            .small()
            .ghost()
            .label("⚙")
            .tooltip(lang.tr("Settings", "设置"))
            .dropdown_menu(move |menu, _, _| {
                let language_app = this.clone();
                let theme_app = this.clone();
                menu.item(
                    PopupMenuItem::new(
                        lang.tr("Language: English → 简体中文", "语言：简体中文 → English"),
                    )
                    .on_click(move |_, _, cx| {
                        language_app
                            .update(cx, |app, cx| app.switch_language(cx))
                            .ok();
                    }),
                )
                .item(
                    PopupMenuItem::new(if dark {
                        lang.tr("Theme: Dark → Light", "主题：深色 → 浅色")
                    } else {
                        lang.tr("Theme: Light → Dark", "主题：浅色 → 深色")
                    })
                    .on_click(move |_, window, cx| {
                        theme_app
                            .update(cx, |app, cx| app.toggle_theme(window, cx))
                            .ok();
                    }),
                )
            })
    }

    fn page_label(&self, task: &Task) -> String {
        task.journal_date()
            .map_or_else(|| task.page().to_owned(), |date| self.locale.journal(date))
    }

    fn page_header(&self, task: &Task, count: usize, gap: bool, p: Palette) -> Div {
        div()
            .when(gap, |el| el.pt(px(if self.compact { 16. } else { 26. })))
            .pb(px(6.))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex()
            .items_center()
            .gap_2()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(div().text_color(rgb(p.faint)).child("▤"))
            .child(self.page_label(task))
            .child(div().text_color(rgb(p.faint)).child(count.to_string()))
    }

    fn task_row(
        &self,
        index: usize,
        ordinal: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = &self.tasks[index];
        let motion = self
            .motion
            .as_ref()
            .filter(|motion| motion.before.same_position(task));
        let can_edit = !self.busy && !self.motion.as_ref().is_some_and(|motion| motion.leaving);
        let done = task.status == TaskMarker::Done;
        let priority = task
            .priority()
            .map(|priority| (priority, p.priority(priority)));
        let selected = self.selected == Some(ordinal);
        let title = self.task_title(task);
        let lang = self.locale;
        let ancestors = task
            .ancestors()
            .iter()
            .map(|title| {
                if title.is_empty() {
                    lang.tr("Untitled block", "未命名块")
                } else {
                    title.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join(" › ");
        let activity_time = self
            .terminal_view()
            .then(|| self.activity.time(task))
            .flatten()
            .and_then(DateTime::from_timestamp_micros)
            .map(|time| {
                let local = time.with_timezone(&Local);
                format!(
                    "{} · {}",
                    lang.task_date(local.date_naive(), self.today),
                    local.format("%H:%M")
                )
            });
        let planning: Vec<_> = [PlanningKind::Scheduled, PlanningKind::Deadline]
            .into_iter()
            .filter_map(|kind| task.date(kind).map(|date| (kind, date)))
            .collect();
        let circle = div()
            .id("complete")
            .size(px(14.))
            .mt(px(3.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .text_xs()
            .text_color(rgb(p.canvas))
            .when(can_edit, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(move |app, _, window, cx| {
                        cx.stop_propagation();
                        app.focus.focus(window);
                        app.update_graph(Some((index, Change::Complete)), cx);
                    }))
            });
        let ring = priority.map_or(p.faint, |(_, tone)| tone);
        let check = |progress: f32| {
            div()
                .w(px(10. * progress))
                .overflow_hidden()
                .child(div().w(px(10.)).child("✓"))
        };
        let circle = if let Some(motion) = motion {
            let was_done = motion.before.status == TaskMarker::Done;
            circle
                .child(check(0.).with_animation(
                    "check",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        el.w(px(10.
                            * if done {
                                delta
                            } else if was_done {
                                1. - delta
                            } else {
                                0.
                            }))
                    },
                ))
                .with_animation(
                    "ring",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        let amount = if done {
                            delta
                        } else if was_done {
                            1. - delta
                        } else {
                            0.
                        };
                        el.border_color(mix(ring, p.green, amount))
                            .bg(gpui::rgba(p.green << 8 | (255. * amount) as u32))
                    },
                )
                .into_any_element()
        } else {
            circle
                .border_color(rgb(if done { p.green } else { ring }))
                .when(done, |el| el.bg(rgb(p.green)).child(check(1.)))
                .into_any_element()
        };
        let next = work_status(task.status);
        let pill = div()
            .id("row-status")
            .rounded_full()
            .border_1()
            .px_2()
            .py(px(2.))
            .text_xs()
            .font_family("monospace")
            .child(task.status.as_str())
            .when_some(next.filter(|_| can_edit), |el, next| {
                el.cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.focus.focus(window);
                        app.update_graph(Some((index, Change::Status(next))), cx);
                    }))
            });
        let tone = p.status(task.status);
        let pill = if let Some(motion) = motion {
            let previous = p.status(motion.before.status);
            pill.with_animation(
                "pill-tone",
                Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                move |el, delta| {
                    el.border_color(mix(previous, tone, delta))
                        .text_color(mix(previous, tone, delta))
                },
            )
            .into_any_element()
        } else {
            pill.border_color(rgb(tone))
                .text_color(rgb(tone))
                .into_any_element()
        };
        let row = div()
            .id(("task", index))
            .flex()
            .items_start()
            .gap_2()
            .px_2()
            .py(px(if self.compact { 5. } else { 10. }))
            .rounded_md()
            .when(selected, |el| el.bg(rgb(p.blue_tint)))
            .hover(move |el| el.bg(rgb(if selected { p.blue_tint } else { p.hover })))
            .child(circle)
            .child(
                div()
                    .id("edit-task")
                    .flex_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.selected = Some(ordinal);
                        app.show_editor(index, window, cx);
                    }))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .min_w_0()
                            .text_sm()
                            .when(!task.is_active(), |el| el.text_color(rgb(p.muted)))
                            .when(done, |el| el.line_through())
                            .child(
                                StyledText::new(title.to_owned())
                                    .with_highlights(title_highlights(title, p)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(p.faint))
                            .when(self.terminal_view(), |el| {
                                el.child(div().truncate().child(self.page_label(task)))
                            })
                            .children(planning.into_iter().filter_map(|(kind, date)| {
                                if kind == PlanningKind::Deadline
                                    && task.date(PlanningKind::Scheduled) == Some(date)
                                {
                                    return None;
                                }
                                let colors = if date == self.today {
                                    Some((p.blue, p.blue_tint))
                                } else if task.is_active() && date < self.today {
                                    Some((p.red, p.red_tint))
                                } else {
                                    None
                                };
                                Some(
                                    div()
                                        .flex_shrink_0()
                                        .rounded_sm()
                                        .px(px(4.))
                                        .when_some(colors, |el, (ink, bg)| {
                                            el.bg(rgb(bg)).text_color(rgb(ink))
                                        })
                                        .child(format!("▦ {}", lang.task_date(date, self.today))),
                                )
                            }))
                            .when(!ancestors.is_empty(), |el| {
                                el.child(div().min_w_0().truncate().child(ancestors))
                            })
                            .when_some(activity_time, |el, time| {
                                el.child(div().flex_shrink_0().child(time))
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .child(format!("#{}", task.block_position())),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .when_some(priority, |el, (priority, color)| {
                        el.child(
                            div()
                                .font_family("monospace")
                                .text_xs()
                                .text_color(rgb(color))
                                .child(format!("⚑ {}", priority.as_str())),
                        )
                    })
                    .child(pill),
            );
        if let Some(motion) = motion.filter(|motion| motion.collapsing) {
            let height = motion
                .height
                .unwrap_or(px(if self.compact { 48. } else { 58. }));
            div()
                .overflow_hidden()
                .child(row)
                .with_animation(
                    "leave",
                    Animation::new(LEAVE_ANIMATION).with_easing(ease_out),
                    move |el, delta| el.h(height * (1. - delta)).opacity(1. - delta),
                )
                .into_any_element()
        } else {
            row.into_any_element()
        }
    }

    fn status_menu(&self, index: usize, id: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let status = self.tasks[index].status;
        let this = cx.weak_entity();
        let busy = self.busy;
        Button::new(id)
            .small()
            .outline()
            .label(format!("{}  ▾", status.as_str()))
            .disabled(busy)
            .dropdown_menu(move |menu, _, _| {
                STATUS_ORDER.into_iter().fold(menu, |menu, marker| {
                    let this = this.clone();
                    menu.item(
                        PopupMenuItem::new(marker.as_str())
                            .checked(status_group(status) == marker)
                            .on_click(move |_, _, cx| {
                                this.update(cx, |app, cx| {
                                    app.update_graph(Some((index, Change::Status(marker))), cx);
                                })
                                .ok();
                            }),
                    )
                })
            })
    }

    fn details(&self, editor: &Editor, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let task = &self.tasks[editor.task];
        let idx = editor.task;
        let priority = task.priority();
        let this = cx.weak_entity();
        let none = lang.tr("None", "无");
        let priority_menu = Button::new("detail-priority")
            .small()
            .outline()
            .label(priority.map_or_else(
                || format!("{none}  ▾"),
                |priority| format!("⚑ {}  ▾", priority.as_str()),
            ))
            .disabled(self.busy)
            .dropdown_menu(move |menu, _, _| {
                [
                    None,
                    Some(Priority::A),
                    Some(Priority::B),
                    Some(Priority::C),
                ]
                .into_iter()
                .fold(menu, |menu, choice| {
                    let this = this.clone();
                    menu.item(
                        PopupMenuItem::new(choice.map_or_else(
                            || none.to_owned(),
                            |priority| format!("⚑ {}", priority.as_str()),
                        ))
                        .checked(choice == priority)
                        .on_click(move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.update_graph(Some((idx, Change::Priority(choice))), cx);
                            })
                            .ok();
                        }),
                    )
                })
            });
        let next_week =
            self.today + Days::new(7 - u64::from(self.today.weekday().num_days_from_monday()));
        let presets = [
            (lang.tr("Today", "今天"), self.today),
            (lang.tr("Tomorrow", "明天"), self.today + Days::new(1)),
            (lang.tr("Next week", "下周"), next_week),
        ];
        let breadcrumb = std::iter::once(self.page_label(task))
            .chain(task.ancestors().iter().cloned())
            .collect::<Vec<_>>()
            .join(" › ");
        let tags = extract_tags(task.title_text())
            .into_iter()
            .map(|tag| format!("#{tag}"));
        let refs = extract_page_refs(task.title_text())
            .into_iter()
            .map(|target| format!("[[{target}]]"));
        let mentions = tags.chain(refs).collect::<Vec<_>>().join("  ");
        let field = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_color(rgb(p.muted)).child(label))
        };
        div()
            .id("task-details")
            .w(relative(0.40))
            .max_w(px(370.))
            .h_full()
            .overflow_y_scroll()
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.tr("Task details", "任务详情")),
                    )
                    .child(
                        button("close-details", "×", p).on_click(
                            cx.listener(|app, _, window, cx| app.close_editor(window, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(lang.tr("TASK TEXT", "任务内容")),
                    )
                    .child(Input::new(&editor.input).h(px(92.)))
                    .when_some(self.error.clone(), |el, error| {
                        el.child(div().text_xs().text_color(rgb(p.red)).child(error))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.faint))
                            .child(if self.busy {
                                lang.tr("Saving…", "正在保存…")
                            } else {
                                lang.tr(
                                    "Ctrl/⌘ + Enter or click away to save",
                                    "按 Ctrl/⌘ + 回车或移开焦点即可保存",
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field(lang.tr("Status", "状态")).child(self.status_menu(
                        idx,
                        "detail-status",
                        cx,
                    )))
                    .child(field(lang.tr("Priority", "优先级")).child(priority_menu))
                    .children(
                        editor
                            .dates
                            .iter()
                            .zip([
                                lang.tr("Scheduled", "计划日期"),
                                lang.tr("Deadline", "截止日期"),
                            ])
                            .map(|(state, label)| {
                                field(label).child(
                                    div().w(px(162.)).flex_shrink_0().child(
                                        DatePicker::new(state)
                                            .placeholder(lang.tr("No date", "无日期"))
                                            .cleanable(true)
                                            .disabled(self.busy)
                                            .presets(
                                                presets
                                                    .iter()
                                                    .map(|(label, day)| {
                                                        DateRangePreset::single(*label, *day)
                                                    })
                                                    .collect(),
                                            ),
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.tr("LOGSEQ SOURCE", "LOGSEQ 来源")),
                    )
                    .child(breadcrumb)
                    .child(format!(
                        "{} #{}",
                        lang.tr("Block", "块"),
                        task.block_position()
                    ))
                    .when(!mentions.is_empty(), |el| {
                        el.child(div().text_color(rgb(p.blue)).child(mentions))
                    }),
            )
    }

    fn heading(&self, total: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .pt(px(24.))
            .pb(px(21.))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.view(self.view)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(lang.date(self.today, true))
                    .child(lang.count(total)),
            )
            .when(self.store.is_none() || total == 0, |el| {
                el.child(
                    div()
                        .mt_6()
                        .text_sm()
                        .text_color(rgb(p.muted))
                        .child(if self.busy {
                            lang.tr("Loading…", "加载中…")
                        } else if self.store.is_none() {
                            lang.tr(
                                "Open a Logseq Markdown graph to see its tasks.",
                                "打开 Logseq Markdown 图谱以查看任务。",
                            )
                        } else {
                            lang.tr("No tasks in this view.", "此视图没有任务。")
                        }),
                )
            })
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .mt_2()
                        .rounded_md()
                        .p_2()
                        .text_sm()
                        .text_color(rgb(p.red))
                        .bg(rgb(p.red_tint))
                        .child(error),
                )
            })
            .when(self.store.is_none() && !self.busy, |el| {
                el.child(
                    div().mt_2().child(
                        button("open-empty", lang.tr("Open graph…", "打开图谱…"), p)
                            .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                    ),
                )
            })
    }
}

impl Render for TodoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.sync_dates)
            && let Some(editor) = &self.editor
        {
            let task = &self.tasks[editor.task];
            for (picker, kind) in editor
                .dates
                .iter()
                .zip([PlanningKind::Scheduled, PlanningKind::Deadline])
            {
                let day = super::Date::Single(task.date(kind));
                picker.update(cx, |picker, cx| {
                    if picker.date() != day {
                        picker.set_date(day, window, cx);
                    }
                });
            }
        }
        let p = Palette::new(self.dark);
        let lang = self.locale;
        let mut total = 0;
        let mut entries = Vec::new();
        for (group, tasks) in self.groups().into_iter().enumerate() {
            entries.push(if self.terminal_view() {
                Entry::Activity {
                    known: self.activity.time(&self.tasks[tasks[0]]).is_some(),
                    gap: group != 0,
                }
            } else {
                Entry::Page {
                    first: tasks[0],
                    count: tasks.len(),
                    gap: group != 0,
                }
            });
            entries.extend(tasks.into_iter().map(|index| {
                let ordinal = total;
                total += 1;
                Entry::Task { index, ordinal }
            }));
        }
        let completed = self.completed_indices().collect::<Vec<_>>();
        if !completed.is_empty() {
            entries.push(Entry::Completed(completed.len()));
            if self.show_completed {
                entries.extend(completed.into_iter().map(|index| Entry::Task {
                    index,
                    ordinal: usize::MAX,
                }));
            }
        }
        let len = entries.len() + 1;
        let old_len = self.entries.len() + 1;
        if self.list.item_count() != old_len {
            self.list.splice(0..self.list.item_count(), len);
        } else if self.entries != entries {
            let prefix = self
                .entries
                .iter()
                .zip(&entries)
                .take_while(|(old, new)| old == new)
                .count();
            let suffix = self.entries[prefix..]
                .iter()
                .rev()
                .zip(entries[prefix..].iter().rev())
                .take_while(|(old, new)| old == new)
                .count();
            self.list
                .splice(prefix + 1..old_len - suffix, len - prefix - suffix - 1);
        }
        self.entries.clone_from(&entries);
        let this: WeakEntity<Self> = cx.weak_entity();
        let body = list(self.list.clone(), move |i, _, cx| {
            this.update(cx, |app, cx| {
                let row: AnyElement = if i == 0 {
                    app.heading(total, p, cx).into_any_element()
                } else {
                    match entries[i - 1] {
                        Entry::Page { first, count, gap } => app
                            .page_header(&app.tasks[first], count, gap, p)
                            .into_any_element(),
                        Entry::Task { index, ordinal } => app.task_row(index, ordinal, p, cx),
                        Entry::Completed(count) => div()
                            .id("completed")
                            .mt_4()
                            .py_2()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .text_color(rgb(p.muted))
                            .text_xs()
                            .cursor_pointer()
                            .child(format!(
                                "{} {} ({count})",
                                if app.show_completed { "▾" } else { "▸" },
                                lang.tr("Completed", "已完成")
                            ))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.show_completed = !app.show_completed;
                                cx.notify();
                            }))
                            .into_any_element(),
                        Entry::Activity { known, gap } => div()
                            .when(gap, |el| el.pt(px(22.)))
                            .pb(px(6.))
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(if known {
                                lang.tr("Recent activity", "近期操作")
                            } else {
                                lang.tr("Time unknown", "时间未知")
                            })
                            .into_any_element(),
                    }
                };
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(div().w_full().max_w(px(640.)).px_6().pb(px(1.)).child(row))
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        });
        div()
            .id("logseq-todo")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::editor_key_down))
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .size_full()
            .flex()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .text_sm()
            .child(self.sidebar(p, cx))
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .h_full()
                    .flex_1()
                    .child(body.size_full())
                    .when(self.undo.is_some(), |el| {
                        el.child(
                            div()
                                .absolute()
                                .bottom_4()
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(rgb(p.line))
                                        .bg(rgb(p.panel))
                                        .px_3()
                                        .py_2()
                                        .shadow_md()
                                        .child(lang.tr("Task updated", "任务已更新"))
                                        .child(
                                            button("undo", lang.tr("Undo", "撤销"), p).on_click(
                                                cx.listener(|app, _, _, cx| app.undo_status(cx)),
                                            ),
                                        ),
                                ),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top_2()
                            .right_3()
                            .flex()
                            .gap_1()
                            .when(self.store.is_some(), |el| {
                                el.child(
                                    button("refresh", lang.tr("↻ Refresh", "↻ 刷新"), p).on_click(
                                        cx.listener(|app, _, _, cx| app.update_graph(None, cx)),
                                    ),
                                )
                            })
                            .child(
                                button(
                                    "density",
                                    if self.compact {
                                        lang.tr("☷ Comfortable", "☷ 宽松")
                                    } else {
                                        lang.tr("☰ Compact", "☰ 紧凑")
                                    },
                                    p,
                                )
                                .on_click(cx.listener(|app, _, _, cx| app.toggle_density(cx))),
                            ),
                    ),
            )
            .when_some(self.editor.as_ref(), |el, editor| {
                el.child(self.details(editor, p, cx))
            })
    }
}

fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}

fn mix(from: u32, to: u32, progress: f32) -> gpui::Rgba {
    let channel = |shift: u32| {
        let start = ((from >> shift) & 255u32) as f32;
        let end = ((to >> shift) & 255u32) as f32;
        ((start + (end - start) * progress).round() as u32) << shift
    };
    rgb(channel(16) | channel(8) | channel(0))
}

fn button(id: &'static str, label: &'static str, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .px_2()
        .py(px(4.))
        .text_xs()
        .text_color(rgb(p.muted))
        .cursor_pointer()
        .hover(move |el| el.bg(rgb(p.hover)))
        .child(label)
}

fn title_highlights(title: &str, p: Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let style = |color| HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    };
    let refs = extract_page_refs(title);
    let tags = extract_tags(title);
    let mut spans = Vec::new();
    let mut iter = title.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        let rest = &title[start..];
        let bracket = if rest.starts_with("#[[") { 3 } else { 2 };
        if (rest.starts_with("[[") || rest.starts_with("#[["))
            && let Some(end) = rest[bracket..]
                .find("]]")
                .map(|offset| start + bracket + offset)
        {
            let content = &title[start + bracket..end];
            if bracket == 3 && tags.iter().any(|tag| tag == content) {
                spans.push((start..end + 2, style(p.green)));
            } else if bracket == 2
                && refs.iter().any(|name| {
                    content
                        .split(['|', ']'])
                        .next()
                        .is_some_and(|target| name.eq_ignore_ascii_case(target.trim()))
                })
            {
                spans.extend([
                    (start..start + 2, style(p.faint)),
                    (start + 2..end, style(p.blue)),
                    (end..end + 2, style(p.faint)),
                ]);
            }
            while iter.next_if(|(i, _)| *i < end + 2).is_some() {}
        } else if ch == '#'
            && !title[..start]
                .ends_with(|ch: char| ch.is_alphanumeric() || ch == '_' || ch == '#' || ch == '[')
        {
            let mut end = start + 1;
            while let Some((i, ch)) =
                iter.next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_' || *ch == '-')
            {
                end = i + ch.len_utf8();
            }
            if tags.iter().any(|tag| tag == &title[start + 1..end]) {
                spans.push((start..end, style(p.green)));
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_markers_without_splitting_utf8() {
        let title = "试试看 [[Home]] #测试 #[[Multi word]] and C#";
        let spans = title_highlights(title, Palette::new(false));
        assert_eq!(
            spans
                .into_iter()
                .map(|(range, _)| &title[range])
                .collect::<Vec<_>>(),
            ["[[", "Home", "]]", "#测试", "#[[Multi word]]"]
        );
    }
}
