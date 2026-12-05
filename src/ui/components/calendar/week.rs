use chrono::{Datelike, NaiveDate};
use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::tooltip::Tooltip;
use logseq_todo::presentation::calendar_week;

use super::CalendarDays;
use super::CalendarEntry;
use super::chip::TaskChips;
use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens, mixed_color};

/// Seven Monday-first columns of the anchor's week; days outside the calendar range stay empty.
#[derive(IntoElement)]
pub(super) struct WeekColumns {
    pub locale: Locale,
    pub today: NaiveDate,
    pub anchor: NaiveDate,
    pub days: CalendarDays,
    pub chips: TaskChips,
    pub palette: Palette,
}

impl RenderOnce for WeekColumns {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        div()
            .flex_1()
            .min_h_0()
            .mt_3()
            .flex()
            .border_t_1()
            .border_l_1()
            .border_color(rgb(p.line))
            .children(calendar_week(self.anchor).map(|day| {
                let column = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .border_r_1()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.canvas));
                match day {
                    Some(day) => column.child(WeekDay {
                        day,
                        today: day == self.today,
                        entries: self.days.get(&day).cloned().unwrap_or_default(),
                        chips: self.chips.clone(),
                        locale: self.locale,
                        palette: p,
                    }),
                    None => column,
                }
            }))
    }
}

/// A day heading over the day's scrollable chips.
#[derive(IntoElement)]
struct WeekDay {
    day: NaiveDate,
    today: bool,
    entries: Vec<CalendarEntry>,
    chips: TaskChips,
    locale: Locale,
    palette: Palette,
}

impl RenderOnce for WeekDay {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, day, today) = (self.palette, self.day, self.today);
        let label = self.locale.week_day(day);
        let day_id = day.num_days_from_ce() as u64;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(today, |el| {
                el.bg(rgb(mixed_color(p.canvas, p.blue_tint, 0.3)))
            })
            .child(
                div()
                    .id(("calendar-week-heading", day_id))
                    .flex()
                    .flex_col()
                    .gap(Tokens::SPACE_4)
                    .justify_center()
                    .items_center()
                    .h(px(58.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.panel))
                    .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
                    .child(
                        div()
                            .text_size(Tokens::TEXT_SMALL)
                            .text_color(rgb(p.muted))
                            .child(
                                self.locale
                                    .weekday_short(day.weekday().number_from_monday()),
                            ),
                    )
                    .child(
                        div()
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(Tokens::RADIUS_MD)
                            .text_size(Tokens::TEXT_BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .when(today, |el| el.bg(rgb(p.blue)).text_color(rgb(p.button_ink)))
                            .child(day.day().to_string()),
                    ),
            )
            .child(
                div()
                    .id(("calendar-week-day", day_id))
                    .debug_selector(move || format!("calendar-week-day-{day}"))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(Tokens::SPACE_6)
                    .children(self.entries.iter().map(|entry| self.chips.chip(entry))),
            )
    }
}
