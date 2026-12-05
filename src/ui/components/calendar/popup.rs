use chrono::NaiveDate;
use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};

use super::chip::TaskChips;
use super::{CalendarEntry, CalendarEvent};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// Every task of one day; it asks to close on its close button or a press outside it.
#[derive(IntoElement)]
pub(super) struct DayPopup {
    pub day: NaiveDate,
    pub entries: Vec<CalendarEntry>,
    pub chips: TaskChips,
    pub locale: Locale,
    pub palette: Palette,
    pub events: EventHandler<CalendarEvent>,
}

impl RenderOnce for DayPopup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p, day) = (self.locale, self.palette, self.day);
        let close = lang.text("calendar-close-day");
        div()
            .id("calendar-day-popup")
            .debug_selector(|| "calendar-day-popup".into())
            .occlude()
            .cursor_default()
            .on_mouse_down_out(self.events.listener(CalendarEvent::CloseDay(day)))
            .on_click(|_, _, cx| cx.stop_propagation())
            .w(px(265.))
            .rounded(Tokens::RADIUS_LG)
            .shadow_lg()
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.canvas))
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pb_2()
                    .mb_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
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
                            .on_click(self.events.stopping_listener(CalendarEvent::CloseDay(day))),
                    ),
            )
            .child(
                div()
                    .id("calendar-popup-tasks")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(self.entries.iter().map(|entry| self.chips.chip(entry)))
                    .when(self.entries.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(p.muted))
                                .child(lang.text("calendar-empty-day")),
                        )
                    }),
            )
    }
}
