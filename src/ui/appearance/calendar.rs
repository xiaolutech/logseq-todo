use chrono::{Datelike, Months, NaiveDate};
use gpui::{
    AvailableSpace, Context, Div, FontWeight, Pixels, Stateful, anchored, canvas, deferred, div,
    prelude::*, px, rgb, size,
};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    tooltip::Tooltip,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::{
    presentation::{calendar_buckets, calendar_weeks},
    tasks::Change,
};

use super::super::TodoApp;
use super::MACOS_TITLEBAR;
use super::theme::{Palette, mixed_color};
use super::widgets::glyph;

const CHIP_HEIGHT: f32 = 20.;
const CHIP_GAP: f32 = 2.;
const CELL_HEADER: f32 = 34.;

impl TodoApp {
    pub(super) fn calendar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let first = self.calendar_month.with_day(1).expect("first day of month");
        let has_graph = self.root.is_some();
        let weeks = calendar_weeks(first);
        let this = cx.weak_entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .pt(if MACOS_TITLEBAR { px(8.) } else { px(12.) })
            .pb_4()
            .child(self.calendar_toolbar(first, has_graph, cx))
            .children(self.update_notice(p, cx))
            .child(self.heading_notices(0, 0, p, cx))
            .when(has_graph, |el| {
                el.child(div().flex().children((1..=7).map(|day| {
                    div()
                        .flex_1()
                        .text_center()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child(self.locale.weekday_short(day))
                })))
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let height = bounds.size.height / weeks.len() as f32;
                            let mut grid = this
                                .update(cx, |app, cx| {
                                    app.calendar_grid(weeks, height, p, cx).into_any_element()
                                })
                                .ok()?;
                            grid.prepaint_as_root(
                                bounds.origin,
                                size(
                                    AvailableSpace::Definite(bounds.size.width),
                                    AvailableSpace::Definite(bounds.size.height),
                                ),
                                window,
                                cx,
                            );
                            Some(grid)
                        },
                        |_, grid, window, cx| {
                            if let Some(mut grid) = grid {
                                grid.paint(window, cx);
                            }
                        },
                    )
                    .flex_1()
                    .min_h_0(),
                )
            })
    }

    fn calendar_toolbar(&self, first: NaiveDate, has_graph: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div()
            .pr(px(56.))
            .flex()
            .flex_wrap()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("calendar-today")
                            .small()
                            .outline()
                            .label(lang.text("today"))
                            .on_click(
                                cx.listener(|app, _, _, cx| app.show_calendar_month(app.today, cx)),
                            ),
                    )
                    .child(self.month_button(first.checked_sub_months(Months::new(1)), false, cx))
                    .child(self.month_button(first.checked_add_months(Months::new(1)), true, cx)),
            )
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(lang.month(first)),
            )
            .when(has_graph, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(168.))
                        .max_w(px(320.))
                        .ml_auto()
                        .child(self.filter_controls(true, Palette::new(self.dark), cx)),
                )
            })
    }

    fn month_button(&self, month: Option<NaiveDate>, next: bool, cx: &mut Context<Self>) -> Button {
        let (id, icon) = if next {
            ("calendar-next-month", "icons/chevron-right.svg")
        } else {
            ("calendar-previous-month", "icons/chevron-left.svg")
        };
        Button::new(id)
            .small()
            .ghost()
            .icon(Icon::empty().path(icon))
            .accessibility_label(self.locale.text(id))
            .tooltip(self.locale.text(id))
            .disabled(month.is_none())
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(month) = month {
                    app.show_calendar_month(month, cx);
                }
            }))
    }

    fn calendar_grid(
        &self,
        weeks: Vec<[Option<NaiveDate>; 7]>,
        row_height: Pixels,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let days = calendar_buckets(
            self.tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| self.filters.matches(task)),
        );
        let slots = ((f32::from(row_height) - CELL_HEADER) / (CHIP_HEIGHT + CHIP_GAP))
            .floor()
            .max(0.) as usize;
        div()
            .size_full()
            .flex()
            .flex_col()
            .border_t_1()
            .border_l_1()
            .border_color(rgb(p.line))
            .children(weeks.into_iter().map(|week| {
                div().flex().flex_1().min_h_0().children(week.map(|day| {
                    let tasks = day
                        .and_then(|day| days.get(&day).map(Vec::as_slice))
                        .unwrap_or_default();
                    self.calendar_cell(day, tasks, slots, p, cx)
                }))
            }))
    }

    fn calendar_cell(
        &self,
        day: Option<NaiveDate>,
        tasks: &[(usize, PlanningKind)],
        slots: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let cell = div()
            .flex_1()
            .min_w_0()
            .border_b_1()
            .border_r_1()
            .border_color(rgb(p.line));
        let Some(day) = day else {
            return cell;
        };
        let lang = self.locale;
        let today = day == self.today;
        let in_month = day.month() == self.calendar_month.month();
        let visible = if tasks.len() > slots {
            slots.saturating_sub(1)
        } else {
            tasks.len()
        };
        let day_id = day.num_days_from_ce() as u64;
        cell.child(
            div()
                .id(("calendar-day", day_id))
                .debug_selector(move || format!("calendar-day-{day}"))
                .relative()
                .size_full()
                .px_1()
                .pt_1()
                .bg(rgb(if in_month { p.panel } else { p.canvas }))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.calendar_popup = Some(day);
                    app.focus.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    div()
                        .mb_1()
                        .size(px(22.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .when(today, |el| el.bg(rgb(p.blue)).text_color(rgb(p.button_ink)))
                        .when(!today && !in_month, |el| el.text_color(rgb(p.faint)))
                        .child(day.day().to_string()),
                )
                .children(
                    tasks
                        .iter()
                        .take(visible)
                        .map(|&(index, kind)| self.calendar_chip(index, kind, p, cx)),
                )
                .when(tasks.len() > visible, |el| {
                    el.child(
                        div()
                            .id("calendar-more")
                            .debug_selector(move || format!("calendar-more-{day}"))
                            .h(px(CHIP_HEIGHT))
                            .px_1()
                            .rounded_sm()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .hover(move |el| el.bg(rgb(p.hover)))
                            .child(lang.count("calendar-more", tasks.len() - visible)),
                    )
                })
                .when(self.calendar_popup == Some(day), |el| {
                    el.child(
                        div().absolute().top_0().left_0().child(
                            deferred(
                                anchored()
                                    .snap_to_window_with_margin(px(8.))
                                    .child(self.calendar_popup(day, tasks, p, cx)),
                            )
                            .with_priority(1),
                        ),
                    )
                }),
        )
    }

    fn calendar_popup(
        &self,
        day: NaiveDate,
        tasks: &[(usize, PlanningKind)],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let lang = self.locale;
        let close = lang.text("calendar-close-day");
        div()
            .id("calendar-day-popup")
            .debug_selector(|| "calendar-day-popup".into())
            .occlude()
            .cursor_default()
            .on_mouse_down_out(cx.listener(move |app, _, _, cx| {
                if app.calendar_popup == Some(day) {
                    app.calendar_popup = None;
                    cx.notify();
                }
            }))
            .on_click(|_, _, cx| cx.stop_propagation())
            .w(px(265.))
            .rounded_md()
            .shadow_lg()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.full_date(day)),
                    )
                    .child(
                        Button::new("calendar-close-day")
                            .small()
                            .ghost()
                            .icon(Icon::empty().path("icons/close.svg"))
                            .accessibility_label(close.clone())
                            .tooltip(close)
                            .on_click(cx.listener(|app, _, _, cx| {
                                cx.stop_propagation();
                                app.calendar_popup = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("calendar-popup-tasks")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(
                        tasks
                            .iter()
                            .map(|&(index, kind)| self.calendar_chip(index, kind, p, cx)),
                    )
                    .when(tasks.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(p.muted))
                                .child(lang.text("calendar-empty-day")),
                        )
                    }),
            )
    }

    fn calendar_chip(
        &self,
        index: usize,
        kind: PlanningKind,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let lang = self.locale;
        let task = &self.tasks[index];
        let done = task.status == TaskMarker::Done;
        let deadline = kind == PlanningKind::Deadline;
        let title = if task.title_text().is_empty() {
            lang.text("untitled-task")
        } else {
            task.title.clone()
        };
        let label = if deadline {
            format!("{}: {title}", lang.text("deadline"))
        } else {
            title.clone()
        };
        let color = if done {
            p.muted
        } else if deadline {
            p.warning_ink
        } else {
            p.blue_ink
        };
        let bg = if done {
            p.hover
        } else if deadline {
            mixed_color(p.panel, p.amber, 0.17)
        } else {
            p.blue_tint
        };
        let selected = self
            .editor
            .as_ref()
            .is_some_and(|editor| &editor.task == task.id());
        div()
            .id(("calendar-chip", index))
            .mb(px(CHIP_GAP))
            .h(px(CHIP_HEIGHT))
            .flex()
            .items_center()
            .gap_1()
            .rounded_sm()
            .px_1()
            .bg(rgb(if selected { p.selected } else { bg }))
            .text_color(rgb(color))
            .text_size(px(11.))
            .cursor_pointer()
            .hover(move |el| el.bg(rgb(mixed_color(bg, p.selected, 0.55))))
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .on_click(cx.listener(move |app, _, window, cx| {
                cx.stop_propagation();
                app.calendar_popup = None;
                app.show_editor(index, window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .id("calendar-complete")
                    .size(px(13.))
                    .rounded_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(rgb(if done { p.green } else { color }))
                    .when(done, |el| {
                        el.bg(rgb(p.green))
                            .child(glyph("icons/check.svg", 9., p.canvas))
                    })
                    .when(!self.busy(), |el| {
                        el.on_click(cx.listener(move |app, _, window, cx| {
                            cx.stop_propagation();
                            app.focus.focus(window, cx);
                            app.update_graph(Some((index, Change::Complete)), cx);
                        }))
                    }),
            )
            .when(deadline, |el| el.child(glyph("icons/flag.svg", 9., color)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(done, |el| el.line_through())
                    .child(title),
            )
    }
}
