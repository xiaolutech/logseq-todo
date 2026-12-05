use chrono::NaiveDate;
use gpui::{
    AnyElement, App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb,
};
use gpui_component::{
    Disableable, Icon, Selectable, Sizable,
    button::{Button, ButtonGroup, ButtonVariants},
};
use logseq_todo::presentation::{CalendarMode, calendar_week};

use super::CalendarEvent;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// Period title, Today and previous/next navigation, the Month/Week switch and a trailing slot.
#[derive(IntoElement)]
pub(super) struct CalendarToolbar {
    pub locale: Locale,
    pub today: NaiveDate,
    pub anchor: NaiveDate,
    pub mode: CalendarMode,
    pub filter: Option<AnyElement>,
    pub palette: Palette,
    pub events: EventHandler<CalendarEvent>,
}

impl RenderOnce for CalendarToolbar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lang = self.locale;
        let title = match self.mode {
            CalendarMode::Month => lang.month(self.anchor),
            CalendarMode::Week => {
                let mut days = calendar_week(self.anchor).into_iter().flatten();
                let start = days.next().unwrap_or(self.anchor);
                lang.week_range(start, days.next_back().unwrap_or(start))
            }
        };
        let mode_button = |id: &'static str, mode: CalendarMode| {
            Button::new(id)
                .label(lang.text(id))
                .selected(self.mode == mode)
                .on_click(self.events.listener(CalendarEvent::SetMode(mode)))
        };
        div()
            .pr(px(56.))
            .pb_5()
            .border_b_1()
            .border_color(rgb(self.palette.line))
            .flex()
            .flex_wrap()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .child(
                div()
                    .text_size(Tokens::TEXT_CALENDAR_TOOLBAR)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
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
                            .on_click(self.events.listener(CalendarEvent::ShowDate(self.today))),
                    )
                    .child(self.period_button(false))
                    .child(self.period_button(true)),
            )
            .child(
                ButtonGroup::new("calendar-mode")
                    .small()
                    .outline()
                    .child(mode_button("calendar-month", CalendarMode::Month))
                    .child(mode_button("calendar-week", CalendarMode::Week)),
            )
            .when_some(self.filter, |el, filter| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(168.))
                        .max_w(Tokens::NARROW_COLUMN_WIDTH)
                        .ml_auto()
                        .child(filter),
                )
            })
    }
}

impl CalendarToolbar {
    fn period_button(&self, next: bool) -> Button {
        let date = self.mode.step(self.anchor, next);
        let id = match (self.mode, next) {
            (CalendarMode::Month, false) => "calendar-previous-month",
            (CalendarMode::Month, true) => "calendar-next-month",
            (CalendarMode::Week, false) => "calendar-previous-week",
            (CalendarMode::Week, true) => "calendar-next-week",
        };
        let icon = if next {
            "icons/chevron-right.svg"
        } else {
            "icons/chevron-left.svg"
        };
        Button::new(id)
            .small()
            .ghost()
            .icon(Icon::empty().path(icon))
            .accessibility_label(self.locale.text(id))
            .tooltip(self.locale.text(id))
            .disabled(date.is_none())
            .when_some(date, |el, date| {
                el.on_click(self.events.listener(CalendarEvent::ShowDate(date)))
            })
    }
}
