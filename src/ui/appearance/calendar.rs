use chrono::{Datelike, Months, NaiveDate};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, rgb};
use gpui_component::{Disableable, Icon, Sizable, button::Button, tooltip::Tooltip};
use logseq_graph::domain::PlanningKind;
use logseq_todo::presentation::{calendar_buckets, calendar_weeks};

use super::super::TodoApp;
use super::theme::{Palette, mixed_color};
use super::widgets::glyph;

const PREVIEW_LIMIT: usize = 2;

impl TodoApp {
    pub(super) fn calendar(
        &self,
        total: usize,
        completed: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = self.locale;
        let selected = self.calendar_day;
        let first = selected.with_day(1).expect("first day of month");
        let today = self.today;
        let count = if self.show_completed {
            total
        } else {
            total + completed
        };
        let days = calendar_buckets(
            self.tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| self.filters.matches(task)),
        );
        div()
            .mt_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.month(first)),
                    )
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
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.select_calendar_day(today, cx);
                                    })),
                            )
                            .child(self.month_button(
                                first.checked_sub_months(Months::new(1)),
                                false,
                                cx,
                            ))
                            .child(self.month_button(
                                first.checked_add_months(Months::new(1)),
                                true,
                                cx,
                            )),
                    ),
            )
            .child(div().flex().children((1..=7).map(|day| {
                div()
                    .flex_1()
                    .text_center()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(lang.weekday_short(day))
            })))
            .child(
                div()
                    .rounded_md()
                    .overflow_hidden()
                    .border_t_1()
                    .border_l_1()
                    .border_color(rgb(p.line))
                    .children(calendar_weeks(first).into_iter().map(|week| {
                        div().flex().children(week.map(|day| {
                            self.calendar_cell(
                                day,
                                day.and_then(|day| days.get(&day).map(Vec::as_slice))
                                    .unwrap_or_default(),
                                p,
                                cx,
                            )
                        }))
                    })),
            )
            .child(
                div()
                    .mt_3()
                    .mb_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .pb_2()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(lang.full_date(selected)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(if count == 0 {
                                lang.text("calendar-empty-day")
                            } else {
                                lang.count("task-count", count)
                            }),
                    ),
            )
    }

    fn month_button(&self, month: Option<NaiveDate>, next: bool, cx: &mut Context<Self>) -> Button {
        let (id, icon) = if next {
            ("calendar-next-month", "icons/arrow-right.svg")
        } else {
            ("calendar-previous-month", "icons/arrow-left.svg")
        };
        Button::new(id)
            .small()
            .outline()
            .icon(Icon::empty().path(icon))
            .tooltip(self.locale.text(id))
            .disabled(month.is_none())
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(month) = month {
                    app.select_calendar_day(month, cx);
                }
            }))
    }

    fn calendar_cell(
        &self,
        day: Option<NaiveDate>,
        tasks: &[(usize, PlanningKind)],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let cell = div()
            .flex_1()
            .min_w_0()
            .h(px(77.))
            .border_b_1()
            .border_r_1()
            .border_color(rgb(p.line));
        let Some(day) = day else {
            return cell;
        };
        let selected = day == self.calendar_day;
        let today = day == self.today;
        let in_month = day.month() == self.calendar_day.month();
        let bg = if selected {
            p.selected
        } else if in_month {
            p.panel
        } else {
            p.canvas
        };
        cell.child(
            div()
                .id(("calendar-day", day.num_days_from_ce() as u64))
                .size_full()
                .overflow_hidden()
                .px_1()
                .bg(rgb(bg))
                .hover(move |el| el.bg(rgb(mixed_color(bg, p.selected, 0.6))))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| app.select_calendar_day(day, cx)))
                .child(
                    div()
                        .mt(px(3.))
                        .mb(px(2.))
                        .size(px(18.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .when(today, |el| el.bg(rgb(p.blue)).text_color(rgb(p.button_ink)))
                        .when(!today && selected, |el| {
                            el.font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.blue))
                        })
                        .when(!today && !selected && !in_month, |el| {
                            el.text_color(rgb(p.faint))
                        })
                        .child(day.day().to_string()),
                )
                .children(tasks.iter().take(PREVIEW_LIMIT).map(|&(index, kind)| {
                    self.calendar_preview(day, index, kind == PlanningKind::Deadline, p, cx)
                }))
                .when(tasks.len() > PREVIEW_LIMIT, |el| {
                    el.child(
                        div()
                            .px_1()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(rgb(p.muted))
                            .child(
                                self.locale
                                    .count("calendar-more", tasks.len() - PREVIEW_LIMIT),
                            ),
                    )
                }),
        )
    }

    fn calendar_preview(
        &self,
        day: NaiveDate,
        index: usize,
        deadline: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let lang = self.locale;
        let title = self.tasks[index].title_text();
        let title = if title.is_empty() {
            lang.text("untitled-task")
        } else {
            title.to_owned()
        };
        let label = if deadline {
            format!("{}: {title}", lang.text("deadline"))
        } else {
            title.clone()
        };
        let color = if deadline { p.warning_ink } else { p.blue_ink };
        div()
            .id(("calendar-preview", index))
            .mb(px(2.))
            .h(px(16.))
            .flex()
            .items_center()
            .gap_1()
            .rounded_sm()
            .px_1()
            .bg(rgb(if deadline {
                mixed_color(p.panel, p.amber, 0.17)
            } else {
                p.blue_tint
            }))
            .text_color(rgb(color))
            .text_size(px(11.))
            .hover(move |el| el.bg(rgb(p.hover)))
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .on_click(cx.listener(move |app, _, window, cx| {
                cx.stop_propagation();
                app.select_calendar_day(day, cx);
                app.selected = Some(app.tasks[index].id().clone());
                app.show_editor(index, window, cx);
            }))
            .when(deadline, |el| el.child(glyph("icons/flag.svg", 9., color)))
            .child(div().min_w_0().truncate().child(title))
    }
}
