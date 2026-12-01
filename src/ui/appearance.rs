use std::ops::Range;

use chrono::{DateTime, Datelike, Days, Local};
use gpui::{
    Animation, AnimationExt as _, AnyElement, ClipboardItem, Context, Div, FontWeight,
    HighlightStyle, Render, Stateful, StyledText, Svg, WeakEntity, Window, div, list, prelude::*,
    px, relative, rgb, svg,
};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DateRangePreset},
    input::Input,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
};
use logseq_graph::document::{extract_page_refs, extract_tags};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Change, Task, View, deadline_soon, status_group};

use super::{Editor, Group, LEAVE_ANIMATION, STATUS_ANIMATION, STATUS_ORDER, TodoApp, work_status};
use crate::locale::Locale;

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
    rail_ink: u32,
    rail_line: u32,
    rail_selected: u32,
    rail_selected_ink: u32,
    blue: u32,
    blue_tint: u32,
    blue_ink: u32,
    button_ink: u32,
    red: u32,
    priority_a: u32,
    priority_c: u32,
    link: u32,
    green: u32,
    amber: u32,
    warning_ink: u32,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                canvas: 0x121416,
                rail: 0x0d0e11,
                panel: 0x191b1d,
                line: 0x252729,
                ink: 0xe3e5e8,
                muted: 0x8c8f95,
                faint: 0x8c8f95,
                hover: 0x191b1d,
                selected: 0x1a2532,
                rail_ink: 0xccced1,
                rail_line: 0x1c1d1f,
                rail_selected: 0x202225,
                rail_selected_ink: 0xeceff2,
                blue: 0x64a1ee,
                blue_tint: 0x202f42,
                blue_ink: 0xbddaff,
                button_ink: 0x0f1216,
                red: 0xf66d67,
                priority_a: 0xf66d67,
                priority_c: 0x6da9e7,
                link: 0x7eb1f3,
                green: 0x72c298,
                amber: 0xf2af48,
                warning_ink: 0xf2af48,
            }
        } else {
            Self {
                canvas: 0xfdfcf9,
                rail: 0xf7f5f1,
                panel: 0xffffff,
                line: 0xe6e4e1,
                ink: 0x221e1a,
                muted: 0x75716b,
                faint: 0x75716b,
                hover: 0xf6f5f2,
                selected: 0xe6effc,
                rail_ink: 0x312d28,
                rail_line: 0xe6e4e1,
                rail_selected: 0xe7e4df,
                rail_selected_ink: 0x191511,
                blue: 0x2971c6,
                blue_tint: 0xe2ecf9,
                blue_ink: 0x0e3a6d,
                button_ink: 0xfcfcfc,
                red: 0xd02c2a,
                priority_a: 0xd73431,
                priority_c: 0x347ec4,
                link: 0x2063b0,
                green: 0x31835d,
                amber: 0xdd881b,
                warning_ink: 0x8c420b,
            }
        }
    }

    fn priority(self, priority: Priority) -> u32 {
        match priority {
            Priority::A => self.priority_a,
            Priority::B => self.amber,
            Priority::C => self.priority_c,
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

    fn pill_border(self, status: TaskMarker) -> u32 {
        match status {
            TaskMarker::Doing
            | TaskMarker::InProgress
            | TaskMarker::Waiting
            | TaskMarker::Wait
            | TaskMarker::Done => mixed_color(self.canvas, self.status(status), 0.4),
            TaskMarker::Now => mixed_color(self.canvas, self.blue, 0.1),
            _ => self.line,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Section {
        section: Group,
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
            View::Today => (Some("icons/sunrise.svg"), p.blue),
            View::Overdue => (Some("icons/circle-alert.svg"), p.red),
            View::Upcoming => (Some("icons/calendar.svg"), p.priority_c),
            View::Anytime => (Some("icons/inbox.svg"), p.muted),
            View::Someday => (Some("icons/archive.svg"), p.muted),
            View::Status(marker) => (None, p.status(marker)),
        };
        div()
            .id(view.label())
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .mb(px(2.))
            .rounded(px(6.))
            .when(selected, |el| {
                el.bg(rgb(p.rail_selected))
                    .text_color(rgb(p.rail_selected_ink))
                    .font_weight(FontWeight::MEDIUM)
            })
            .hover(move |el| {
                el.bg(rgb(if selected {
                    p.rail_selected
                } else {
                    mixed_color(p.rail, p.rail_selected, 0.6)
                }))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| app.switch_view(view, window, cx)))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match icon {
                        Some(path) => glyph(path, 16., tone).into_any_element(),
                        None => div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb(tone))
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .when(matches!(view, View::Status(_)), |el| {
                        el.font_family("monospace").text_size(px(12.5))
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
            || lang.text("no-graph").to_owned(),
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
            .w(px(224.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(p.rail))
            .border_r_1()
            .border_color(rgb(p.rail_line))
            .text_color(rgb(p.rail_ink))
            .px_3()
            .py_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(36.))
                    .gap_2()
                    .px(px(10.))
                    .child(
                        div()
                            .size(px(24.))
                            .rounded(px(6.))
                            .bg(rgb(p.blue))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph("icons/check.svg", 14., p.button_ink)),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(lang.text("app-name")),
                        ),
                    )
                    .child(self.settings(cx)),
            )
            .child(
                div()
                    .id("open-graph")
                    .mx(px(10.))
                    .mt_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(path.clone()))
                    .child("▾")
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(path.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
            )
            .child(
                div()
                    .id("sidebar-views")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .mt_6()
                    .children(
                        View::PLANNING.map(|view| self.nav(view, self.view_count(view), p, cx)),
                    )
                    .when(!statuses.is_empty(), |el| {
                        el.child(
                            div()
                                .mt_7()
                                .mb(px(6.))
                                .px(px(10.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.faint))
                                .child(lang.text("by-status")),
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
                    .px(px(10.))
                    .pt_2()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(div().mb_1().child(lang.text("shortcuts")))
                    .children(
                        [
                            ("j / k", lang.text("shortcut-move")),
                            ("x", lang.text("shortcut-complete")),
                            ("w", lang.text("shortcut-work")),
                            ("e", lang.text("shortcut-edit")),
                            ("1–0", lang.text("shortcut-view")),
                            ("t / d", lang.text("shortcut-appearance")),
                        ]
                        .map(|(key, text)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div().min_w(px(34.)).child(
                                        div()
                                            .px_1()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(rgb(p.line))
                                            .bg(rgb(p.canvas))
                                            .font_family("monospace")
                                            .text_size(px(10.))
                                            .child(key),
                                    ),
                                )
                                .child(text)
                        }),
                    ),
            )
    }

    fn settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let dark = self.dark;
        let compact = self.compact;
        let has_graph = self.store.is_some();
        let this = cx.weak_entity();
        Button::new("settings")
            .small()
            .ghost()
            .label("⚙")
            .tooltip(lang.text("settings"))
            .dropdown_menu(move |menu, window, cx| {
                let theme_app = this.clone();
                let language_app = this.clone();
                let density_app = this.clone();
                let menu = menu
                    .submenu(lang.text("density"), window, cx, move |menu, _, _| {
                        [(false, "comfortable"), (true, "compact")]
                            .into_iter()
                            .fold(menu, |menu, (value, label)| {
                                let app = density_app.clone();
                                menu.item(
                                    PopupMenuItem::new(lang.text(label))
                                        .checked(compact == value)
                                        .on_click(move |_, _, cx| {
                                            app.update(cx, |app, cx| {
                                                if app.compact != value {
                                                    app.toggle_density(cx);
                                                }
                                            })
                                            .ok();
                                        }),
                                )
                            })
                    })
                    .submenu(lang.text("language"), window, cx, move |menu, _, _| {
                        Locale::available().fold(menu, |menu, locale| {
                            let app = language_app.clone();
                            menu.item(
                                PopupMenuItem::new(locale.text("language-name"))
                                    .checked(locale == lang)
                                    .on_click(move |_, _, cx| {
                                        app.update(cx, |app, cx| app.switch_language(locale, cx))
                                            .ok();
                                    }),
                            )
                        })
                    })
                    .submenu(
                        lang.text("theme"),
                        window,
                        cx,
                        move |menu: PopupMenu, _, _| {
                            [(false, "light"), (true, "dark")].into_iter().fold(
                                menu,
                                |menu, (value, label)| {
                                    let app = theme_app.clone();
                                    menu.item(
                                        PopupMenuItem::new(lang.text(label))
                                            .checked(dark == value)
                                            .on_click(move |_, window, cx| {
                                                app.update(cx, |app, cx| {
                                                    if app.dark != value {
                                                        app.toggle_theme(window, cx);
                                                    }
                                                })
                                                .ok();
                                            }),
                                    )
                                },
                            )
                        },
                    );
                if has_graph {
                    let app = this.clone();
                    menu.separator()
                        .item(
                            PopupMenuItem::new(lang.text("refresh")).on_click(move |_, _, cx| {
                                app.update(cx, |app, cx| app.update_graph(None, cx)).ok();
                            }),
                        )
                } else {
                    menu
                }
            })
    }

    fn page_label(&self, task: &Task) -> String {
        task.journal_date()
            .map_or_else(|| task.page().to_owned(), |date| self.locale.journal(date))
    }

    fn section_header(
        &self,
        section: Group,
        task: &Task,
        count: usize,
        gap: bool,
        p: Palette,
    ) -> Div {
        let tone = if section == Group::Overdue {
            p.red
        } else {
            p.muted
        };
        let (label, icon) = match section {
            Group::Working => (self.locale.text("working-group"), "icons/pin.svg"),
            Group::Today => (self.locale.text("today-group"), "icons/file-text.svg"),
            Group::Overdue => (self.locale.text("overdue"), "icons/circle-alert.svg"),
            Group::Date(date) => (self.locale.full_date(date), "icons/calendar.svg"),
            Group::Month(date) => (self.locale.month(date), "icons/archive.svg"),
            Group::Page | Group::Activity => (self.page_label(task), "icons/file-text.svg"),
        };
        div()
            .when(gap, |el| el.pt(px(if self.compact { 20. } else { 32. })))
            .pb_2()
            .px_3()
            .border_b_1()
            .border_color(rgb(p.line))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(tone))
            .child(glyph(icon, 14., tone))
            .child(label)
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
        let lang = self.locale;
        let title = if task.title_text().is_empty() {
            lang.text("untitled-task")
        } else {
            task.title.clone()
        };
        let ancestors = task
            .ancestors()
            .iter()
            .map(|title| {
                if title.is_empty() {
                    lang.text("untitled-block")
                } else {
                    title.clone()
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
            .size(px(18.))
            .mt(px(2.))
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
        let ring = priority.map_or(mixed_color(p.canvas, p.muted, 0.5), |(_, tone)| tone);
        let checked = p.green;
        let check = |progress: f32| {
            div().w(px(12. * progress)).overflow_hidden().child(glyph(
                "icons/check.svg",
                12.,
                p.canvas,
            ))
        };
        let circle = if let Some(motion) = motion {
            let was_done = motion.before.status == TaskMarker::Done;
            circle
                .child(check(0.).with_animation(
                    "check",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        el.w(px(12.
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
                        el.border_color(mix(ring, checked, amount))
                            .bg(gpui::rgba(checked << 8 | (255. * amount) as u32))
                    },
                )
                .into_any_element()
        } else {
            circle
                .border_color(rgb(if done { checked } else { ring }))
                .when(done, |el| el.bg(rgb(checked)).child(check(1.)))
                .into_any_element()
        };
        let next = work_status(task.status);
        let pill = div()
            .id("row-status")
            .mt(px(2.))
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .px(px(6.))
            .line_height(px(18.))
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when(task.status == TaskMarker::Later, |el| el.border_dashed())
            .when(task.status == TaskMarker::Now, |el| {
                el.bg(rgb(mixed_color(p.canvas, p.blue, 0.1)))
            })
            .when(status_group(task.status) == TaskMarker::Canceled, |el| {
                el.line_through()
            })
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
        let border = p.pill_border(task.status);
        let pill = if let Some(motion) = motion {
            let previous = p.status(motion.before.status);
            let previous_border = p.pill_border(motion.before.status);
            pill.with_animation(
                "pill-tone",
                Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                move |el, delta| {
                    el.border_color(mix(previous_border, border, delta))
                        .text_color(mix(previous, tone, delta))
                },
            )
            .into_any_element()
        } else {
            pill.border_color(rgb(border))
                .text_color(rgb(tone))
                .into_any_element()
        };
        let row = div()
            .id(("task", index))
            .flex()
            .items_start()
            .gap_2()
            .px_3()
            .py(px(if self.compact { 6. } else { 12. }))
            .rounded(px(8.))
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .child(circle)
            .child(pill)
            .when_some(priority, |el, (priority, color)| {
                el.child(
                    self.priority_menu(
                        index,
                        Button::new("row-priority")
                            .ghost()
                            .mt(px(2.))
                            .h(px(20.))
                            .px(px(6.))
                            .rounded_full()
                            .border_color(rgb(mixed_color(p.canvas, color, 0.32)))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(color))
                            .label(format!("#{}", priority.as_str()))
                            .disabled(!can_edit),
                        cx,
                    ),
                )
            })
            .child(
                div()
                    .id("task-content")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        div()
                            .id("edit-task")
                            .max_w_full()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.selected = Some(ordinal);
                                app.show_editor(index, window, cx);
                            }))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                        div()
                            .min_w_0()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .when(!task.is_active(), |el| el.text_color(rgb(p.muted)))
                            .when(done, |el| el.line_through())
                            .child(
                                StyledText::new(title.clone())
                                    .with_highlights(title_highlights(&title, p)),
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
                            .when(
                                self.terminal_view()
                                    || matches!(
                                        self.view,
                                        View::Today | View::Upcoming | View::Someday
                                    ),
                                |el| el.child(div().truncate().child(self.page_label(task))),
                            )
                            .children(planning.into_iter().filter_map(|(kind, date)| {
                                let due_soon = self.view == View::Today
                                    && task.is_active()
                                    && kind == PlanningKind::Deadline
                                    && deadline_soon(date, self.today);
                                if kind == PlanningKind::Deadline
                                    && !due_soon
                                    && task.date(PlanningKind::Scheduled) == Some(date)
                                {
                                    return None;
                                }
                                let colors = if due_soon {
                                    Some((p.warning_ink, mixed_color(p.canvas, p.amber, 0.16)))
                                } else if task.is_active() && date == self.today {
                                    Some((p.blue_ink, p.blue_tint))
                                } else if task.is_active() && date < self.today {
                                    Some((p.red, mixed_color(p.canvas, p.red, 0.1)))
                                } else {
                                    None
                                };
                                Some(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .rounded(px(6.))
                                        .px(px(6.))
                                        .py(px(2.))
                                        .when_some(colors, |el, (ink, bg)| {
                                            el.bg(rgb(bg)).text_color(rgb(ink))
                                        })
                                        .child(glyph(
                                            if kind == PlanningKind::Scheduled {
                                                "icons/calendar.svg"
                                            } else {
                                                "icons/calendar-clock.svg"
                                            },
                                            12.,
                                            colors.map_or(p.muted, |(ink, _)| ink),
                                        ))
                                        .child(lang.task_date(date, self.today)),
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
                ),
            );
        if let Some(motion) = motion.filter(|motion| motion.collapsing) {
            let height = motion
                .height
                .unwrap_or(px(if self.compact { 58. } else { 70. }));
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

    fn priority_menu(&self, index: usize, trigger: Button, cx: &Context<Self>) -> impl IntoElement {
        let priority = self.tasks[index].priority();
        let this = cx.weak_entity();
        let none = self.locale.text("no-priority");
        trigger.dropdown_menu(move |menu, _, _| {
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
                            app.update_graph(Some((index, Change::Priority(choice))), cx);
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
        let priority_menu = self.priority_menu(
            idx,
            Button::new("detail-priority")
                .small()
                .outline()
                .label(task.priority().map_or_else(
                    || format!("{}  ▾", lang.text("no-priority")),
                    |priority| format!("⚑ {}  ▾", priority.as_str()),
                ))
                .disabled(self.busy),
            cx,
        );
        let next_week =
            self.today + Days::new(7 - u64::from(self.today.weekday().num_days_from_monday()));
        let presets = [
            (lang.text("today"), self.today),
            (lang.text("tomorrow"), self.today + Days::new(1)),
            (lang.text("next-week"), next_week),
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
        let field = |label: String| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_color(rgb(p.muted)).child(label))
        };
        let option = |label: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xs().text_color(rgb(p.muted)).child(label))
        };
        div()
            .id("task-details")
            .w(relative(0.40))
            .max_w(px(360.))
            .h_full()
            .overflow_y_scroll()
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.canvas))
            .p_6()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .pb_3()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .font_weight(FontWeight::MEDIUM)
                            .child(lang.text("task-details")),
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
                            .child(lang.text("task-text")),
                    )
                    .child(
                        Input::new(&editor.input)
                            .appearance(false)
                            .h(px(92.))
                            .text_lg(),
                    )
                    .when_some(self.error.clone(), |el, error| {
                        el.child(div().text_xs().text_color(rgb(p.red)).child(error))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.faint))
                            .child(if self.busy {
                                lang.text("saving")
                            } else {
                                lang.text("save-hint")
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
                    .child(
                        div()
                            .flex()
                            .gap_5()
                            .child(option(lang.text("status")).child(self.status_menu(
                                idx,
                                "detail-status",
                                cx,
                            )))
                            .child(option(lang.text("priority")).child(priority_menu)),
                    )
                    .children(
                        editor
                            .dates
                            .iter()
                            .zip([lang.text("scheduled"), lang.text("deadline")])
                            .map(|(state, label)| {
                                field(label).child(
                                    div().w(px(162.)).flex_shrink_0().child(
                                        DatePicker::new(state)
                                            .placeholder(lang.text("no-date"))
                                            .cleanable(true)
                                            .disabled(self.busy)
                                            .presets(
                                                presets
                                                    .iter()
                                                    .map(|(label, day)| {
                                                        DateRangePreset::single(label.clone(), *day)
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
                            .flex()
                            .items_center()
                            .gap_2()
                            .mb_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(glyph("icons/file-text.svg", 14., p.muted))
                            .child(lang.text("source")),
                    )
                    .child(div().text_sm().text_color(rgb(p.link)).child(breadcrumb))
                    .child(lang.count("block-number", task.block_position() as usize))
                    .when(!mentions.is_empty(), |el| {
                        el.child(div().text_color(rgb(p.blue)).child(mentions))
                    }),
            )
    }

    fn heading(&self, total: usize, completed: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .pt(px(67.))
            .pb_8()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.view(self.view)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(if self.view == View::Upcoming {
                        lang.text("upcoming-range")
                    } else {
                        lang.heading_date(self.today)
                    })
                    .child(lang.count("task-count", total)),
            )
            .when(self.busy, |el| {
                el.child(
                    div()
                        .mt_6()
                        .text_sm()
                        .text_color(rgb(p.muted))
                        .child(lang.text("loading")),
                )
            })
            .when(
                self.store.is_some()
                    && !self.busy
                    && total + completed == 0
                    && self.error.is_none(),
                |el| {
                    el.child(
                        div()
                            .py(px(96.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .text_center()
                            .when(self.view == View::Today, |empty| {
                                empty
                                    .child(
                                        div()
                                            .size(px(64.))
                                            .rounded_full()
                                            .bg(rgb(p.blue_tint))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .mb_5()
                                            .child(glyph("icons/sun.svg", 28., p.blue)),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(lang.text("empty-today")),
                                    )
                                    .child(
                                        div()
                                            .mt(px(6.))
                                            .max_w(px(320.))
                                            .text_color(rgb(p.muted))
                                            .child(lang.text("empty-today-hint")),
                                    )
                            })
                            .when(self.view != View::Today, |empty| {
                                empty.text_color(rgb(p.muted)).child(lang.text("no-tasks"))
                            }),
                    )
                },
            )
            .when_some(
                self.external_draft
                    .as_ref()
                    .map(|_| lang.text("error-stale-task"))
                    .or_else(|| self.error.clone()),
                |el, error| {
                    el.child(
                        div()
                            .mt_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(mixed_color(p.canvas, p.red, 0.25)))
                            .p_3()
                            .flex()
                            .items_start()
                            .gap_3()
                            .text_sm()
                            .text_color(rgb(p.red))
                            .bg(rgb(mixed_color(p.canvas, p.red, 0.1)))
                            .child(glyph("icons/circle-alert.svg", 16., p.red))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(error)
                                    .when(self.external_draft.is_some(), |el| {
                                        el.child(
                                            div().mt_2().child(
                                                button("copy-draft", lang.text("copy-draft"), p)
                                                    .on_click(cx.listener(|app, _, _, cx| {
                                                        if let Some(draft) =
                                                            app.external_draft.take()
                                                        {
                                                            cx.write_to_clipboard(
                                                                ClipboardItem::new_string(draft),
                                                            );
                                                            cx.notify();
                                                        }
                                                    })),
                                            ),
                                        )
                                    })
                                    .when(
                                        self.external_draft.is_none()
                                            && self.store.is_some()
                                            && !self.busy,
                                        |el| {
                                            el.child(
                                                div().mt_2().child(
                                                    button(
                                                        "error-refresh",
                                                        lang.text("refresh"),
                                                        p,
                                                    )
                                                    .on_click(cx.listener(|app, _, _, cx| {
                                                        app.update_graph(None, cx)
                                                    })),
                                                ),
                                            )
                                        },
                                    ),
                            ),
                    )
                },
            )
            .when(self.store.is_none() && !self.busy, |el| {
                el.child(
                    div()
                        .py(px(80.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_center()
                        .gap_2()
                        .child(glyph("icons/folder-open.svg", 40., p.muted))
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::MEDIUM)
                                .child(lang.text("no-graph-title")),
                        )
                        .child(
                            div()
                                .max_w(px(320.))
                                .text_color(rgb(p.muted))
                                .child(lang.text("open-graph-hint")),
                        )
                        .child(
                            div().mt_4().child(
                                Button::new("open-empty")
                                    .primary()
                                    .label(lang.text("open-graph-action"))
                                    .on_click(cx.listener(|app, _, _, cx| app.choose_graph(cx))),
                            ),
                        ),
                )
            })
    }
}

impl Render for TodoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.sync_title)
            && let Some(editor) = &self.editor
        {
            let title = self.tasks[editor.task].editable_text();
            editor
                .input
                .update(cx, |input, cx| input.set_value(title, window, cx));
        }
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
        for (group, (section, tasks)) in self.groups().into_iter().enumerate() {
            entries.push(if section == Group::Activity {
                Entry::Activity {
                    known: self.activity.time(&self.tasks[tasks[0]]).is_some(),
                    gap: group != 0,
                }
            } else {
                Entry::Section {
                    section,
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
        let completed_count = completed.len();
        if !completed.is_empty() {
            entries.push(Entry::Completed(completed.len()));
            if self.show_completed {
                entries.extend(completed.into_iter().enumerate().map(|(ordinal, index)| {
                    Entry::Task {
                        index,
                        ordinal: total + ordinal,
                    }
                }));
            }
        }
        let len = entries.len() + 1;
        let old_len = self.entries.len() + 1;
        if let Some((mut offset, anchor)) = self.external_anchor.take() {
            if let Some((task, section)) = anchor
                && let Some(index) = entries.iter().position(|entry| match *entry {
                    Entry::Task { index, .. } => !section && task == index,
                    Entry::Section { first, .. } => section && task == first,
                    _ => false,
                })
            {
                offset.item_ix = index + 1;
            }
            self.list.splice(0..self.list.item_count(), len);
            self.list.scroll_to(offset);
        } else if self.list.item_count() != old_len {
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
                    app.heading(total, completed_count, p, cx)
                        .into_any_element()
                } else {
                    match entries[i - 1] {
                        Entry::Section {
                            section,
                            first,
                            count,
                            gap,
                        } => app
                            .section_header(section, &app.tasks[first], count, gap, p)
                            .into_any_element(),
                        Entry::Task { index, ordinal } => app.task_row(index, ordinal, p, cx),
                        Entry::Completed(count) => div()
                            .id("completed")
                            .mt_10()
                            .py_2()
                            .px_3()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .text_color(rgb(p.muted))
                            .text_xs()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(glyph(
                                if app.show_completed {
                                    "icons/chevron-down.svg"
                                } else {
                                    "icons/chevron-right.svg"
                                },
                                14.,
                                p.muted,
                            ))
                            .child(lang.count("completed-count", count))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.toggle_completed(cx);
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
                                lang.text("recent-activity")
                            } else {
                                lang.text("unknown-time")
                            })
                            .into_any_element(),
                    }
                };
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(div().w_full().max_w(px(768.)).px_8().pb(px(1.)).child(row))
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
                    .when_some(self.undo.as_ref(), |el, undo| {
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
                                        .child(lang.text(if undo.task.status == TaskMarker::Done {
                                            "task-completed"
                                        } else {
                                            "task-updated"
                                        }))
                                        .child(button("undo", lang.text("undo"), p).on_click(
                                            cx.listener(|app, _, _, cx| app.undo_status(cx)),
                                        )),
                                ),
                        )
                    })
                    .child(
                        div().absolute().top_3().right_8().child(
                            Button::new("toolbar-theme")
                                .small()
                                .ghost()
                                .icon(Icon::empty().path(if self.dark {
                                    "icons/sun.svg"
                                } else {
                                    "icons/moon.svg"
                                }))
                                .tooltip(lang.text(if self.dark {
                                    "theme-light"
                                } else {
                                    "theme-dark"
                                }))
                                .on_click(
                                    cx.listener(|app, _, window, cx| app.toggle_theme(window, cx)),
                                ),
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
    rgb(mixed_color(from, to, progress))
}

fn mixed_color(from: u32, to: u32, progress: f32) -> u32 {
    let channel = |shift: u32| {
        let start = ((from >> shift) & 255u32) as f32;
        let end = ((to >> shift) & 255u32) as f32;
        ((start + (end - start) * progress).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn glyph(path: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

fn button(id: &'static str, label: impl Into<gpui::SharedString>, p: Palette) -> Stateful<Div> {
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
        .child(label.into())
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
                    (start..start + 2, style(mixed_color(p.canvas, p.link, 0.4))),
                    (start + 2..end, style(p.link)),
                    (end..end + 2, style(mixed_color(p.canvas, p.link, 0.4))),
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
