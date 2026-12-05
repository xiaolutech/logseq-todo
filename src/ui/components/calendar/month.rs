use chrono::{Datelike, NaiveDate};
use gpui::{
    App, AvailableSpace, Div, FontWeight, IntoElement, Pixels, RenderOnce, Window, anchored,
    canvas, deferred, div, prelude::*, px, rgb, size,
};
use logseq_todo::presentation::calendar_weeks;

use super::chip::{CHIP_GAP, CHIP_HEIGHT, TaskChips};
use super::popup::DayPopup;
use super::{CalendarDays, CalendarEntry, CalendarEvent};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mixed_color};

const CELL_HEADER: f32 = 38.;

/// Monday-first weeks of the anchor's month; rows share the measured height, and each cell shows
/// the chips that fit and opens the rest in a popup.
#[derive(IntoElement)]
pub(super) struct MonthGrid {
    pub locale: Locale,
    pub today: NaiveDate,
    pub anchor: NaiveDate,
    pub open_day: Option<NaiveDate>,
    pub days: CalendarDays,
    pub chips: TaskChips,
    pub palette: Palette,
    pub events: EventHandler<CalendarEvent>,
}

impl RenderOnce for MonthGrid {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let weekdays = div().flex().children((1..=7).map(|day| {
            div()
                .flex_1()
                .py_3()
                .text_center()
                .text_size(Tokens::TEXT_SMALL)
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(p.muted))
                .child(self.locale.weekday_short(day))
        }));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(weekdays)
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let mut grid = self.weeks(bounds.size.height).into_any_element();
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
    }
}

impl MonthGrid {
    fn weeks(self, height: Pixels) -> Div {
        let weeks = calendar_weeks(self.anchor);
        let row_height = f32::from(height) / weeks.len() as f32;
        let slots = ((row_height - CELL_HEADER) / (CHIP_HEIGHT + CHIP_GAP))
            .floor()
            .max(0.) as usize;
        let p = self.palette;
        div()
            .size_full()
            .flex()
            .flex_col()
            .border_t_1()
            .border_l_1()
            .border_color(rgb(p.line))
            .children(weeks.into_iter().map(|week| {
                div().flex().flex_1().min_h_0().children(week.map(|day| {
                    let Some(day) = day else {
                        return cell_frame(p).into_any_element();
                    };
                    MonthDay {
                        day,
                        today: day == self.today,
                        in_month: day.month() == self.anchor.month(),
                        entries: self.days.get(&day).cloned().unwrap_or_default(),
                        slots,
                        open: self.open_day == Some(day),
                        chips: self.chips.clone(),
                        locale: self.locale,
                        palette: p,
                        events: self.events.clone(),
                    }
                    .into_any_element()
                }))
            }))
    }
}

fn cell_frame(p: Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .border_b_1()
        .border_r_1()
        .border_color(rgb(p.line))
}

/// One month cell: `slots` chips fit, so overflow keeps a row for the "more" link.
#[derive(IntoElement)]
struct MonthDay {
    day: NaiveDate,
    today: bool,
    in_month: bool,
    entries: Vec<CalendarEntry>,
    slots: usize,
    open: bool,
    chips: TaskChips,
    locale: Locale,
    palette: Palette,
    events: EventHandler<CalendarEvent>,
}

impl RenderOnce for MonthDay {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, day, today, in_month) = (self.palette, self.day, self.today, self.in_month);
        let count = self.entries.len();
        let visible = if count > self.slots {
            self.slots.saturating_sub(1)
        } else {
            count
        };
        cell_frame(p).child(
            div()
                .id(("calendar-day", day.num_days_from_ce() as u64))
                .debug_selector(move || format!("calendar-day-{day}"))
                .relative()
                .size_full()
                .px(Tokens::SPACE_6)
                .pt(Tokens::SPACE_6)
                .bg(rgb(if in_month { p.canvas } else { p.panel }))
                .when(today, |el| {
                    el.bg(rgb(mixed_color(p.canvas, p.blue_tint, 0.3)))
                })
                .cursor_pointer()
                .on_click(self.events.listener(CalendarEvent::OpenDay(day)))
                .child(
                    div()
                        .mb_1()
                        .size(px(24.))
                        .rounded(Tokens::RADIUS_MD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(Tokens::TEXT_BODY)
                        .font_weight(FontWeight::MEDIUM)
                        .when(today, |el| el.bg(rgb(p.blue)).text_color(rgb(p.button_ink)))
                        .when(!today && !in_month, |el| el.text_color(rgb(p.faint)))
                        .child(day.day().to_string()),
                )
                .children(
                    self.entries
                        .iter()
                        .take(visible)
                        .map(|entry| self.chips.chip(entry)),
                )
                .when(count > visible, |el| {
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
                            .child(self.locale.count("calendar-more", count - visible)),
                    )
                })
                .when(self.open, |el| {
                    el.child(
                        div().absolute().top_0().left_0().child(
                            deferred(
                                anchored()
                                    .snap_to_window_with_margin(Tokens::SPACE_8)
                                    .child(DayPopup {
                                        day,
                                        entries: self.entries,
                                        chips: self.chips,
                                        locale: self.locale,
                                        palette: p,
                                        events: self.events,
                                    }),
                            )
                            .with_priority(1),
                        ),
                    )
                }),
        )
    }
}
