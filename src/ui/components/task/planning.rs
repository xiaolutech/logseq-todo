use chrono::{Datelike, Days, Months, NaiveDate};
use gpui::{
    Anchor, App, ElementId, FocusHandle, KeyBinding, Window, actions, div, prelude::*, px, rgb,
};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    popover::Popover,
};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::DateKind;

use super::{
    menu::{MENU_GAP, MENU_ITEM_INSET, left_aligned_button_content, menu_surface},
    meta::TaskDate,
};
use crate::{
    locale::Locale,
    ui::{
        events::EventHandler,
        theme::{Palette, Tokens, mix},
        widgets::glyph,
    },
};

const DATE_CHOICE_CONTEXT: &str = "TaskDateChoice";
const CALENDAR_CONTEXT: &str = "TaskDateCalendar";
actions!(
    task_date_calendar,
    [
        ActivateDateChoice,
        PreviousDay,
        NextDay,
        PreviousWeek,
        NextWeek,
        PickDay
    ]
);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", ActivateDateChoice, Some(DATE_CHOICE_CONTEXT)),
        KeyBinding::new("space", ActivateDateChoice, Some(DATE_CHOICE_CONTEXT)),
        KeyBinding::new("left", PreviousDay, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("right", NextDay, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("up", PreviousWeek, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("down", NextWeek, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("enter", PickDay, Some(CALENDAR_CONTEXT)),
    ]);
}

struct CalendarState {
    day: Option<NaiveDate>,
    focus: FocusHandle,
}

#[derive(Clone)]
pub(super) struct PlanningMenu {
    pub id: ElementId,
    pub kind: PlanningKind,
    pub current: Option<NaiveDate>,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
    pub on_change: EventHandler<Option<NaiveDate>>,
    /// Whether the picker is driven open from outside the pointer; `None` lets it keep its own
    /// open state.
    pub open: Option<bool>,
    /// Hears when the picker opens or closes, so the row can follow it.
    pub on_open_change: Option<EventHandler<bool>>,
}

#[derive(Clone, Copy)]
pub(super) enum DateAnchor {
    Icon,
    Tag(gpui::Pixels),
}

impl PlanningMenu {
    pub(super) fn attach(
        self,
        trigger: Button,
        anchor: DateAnchor,
        window: &mut Window,
        cx: &mut App,
    ) -> Popover {
        let left = match anchor {
            DateAnchor::Icon => px(0.),
            DateAnchor::Tag(padding) => MENU_ITEM_INSET - padding,
        };
        let state = window.use_keyed_state(
            ElementId::NamedChild(self.id.clone().into(), "calendar".into()),
            cx,
            |_, cx| CalendarState {
                day: None,
                focus: cx.focus_handle(),
            },
        );
        let state_for_open = state.clone();
        let on_open_change = self.on_open_change.clone();
        let popover = Popover::new(self.id.clone())
            .trigger(trigger)
            .anchor(match anchor {
                DateAnchor::Icon => Anchor::TopRight,
                DateAnchor::Tag(_) => Anchor::TopLeft,
            })
            .offset(MENU_GAP)
            .appearance(false);
        let popover = match self.open {
            Some(open) => popover.open(open),
            None => popover,
        };
        popover
            .on_open_change(move |open, window, cx| {
                if *open {
                    state_for_open.update(cx, |state, _| state.day = None);
                }
                if let Some(handler) = &on_open_change {
                    handler.emit(*open, window, cx);
                }
            })
            .content(move |_, window, cx| {
                let popover = cx.entity();
                let state = state.clone();
                let menu = self.clone();
                let pick = EventHandler::new({
                    let popover = popover.clone();
                    move |day, window, cx| {
                        popover.update(cx, |state, cx| state.dismiss(window, cx));
                        if menu.current != day {
                            menu.on_change.emit(day, window, cx);
                        }
                    }
                });
                let cursor = state.read(cx).day;
                let body = menu_surface(self.palette)
                    .relative()
                    .left(-left)
                    .min_w(px(132.))
                    .debug_selector(|| "row-planning-menu".into());
                if let Some(day) = cursor {
                    return body.child(self.calendar(day, state, pick, window, cx));
                }
                let glyph_name = match self.kind {
                    PlanningKind::Scheduled => "icons/calendar.svg",
                    PlanningKind::Deadline => "icons/flag.svg",
                };
                let pick_date = self.locale.text("pick-date");
                let clear = self.locale.text("clear-date");
                let start = self.current.unwrap_or(self.today);
                let open_calendar = EventHandler::new(move |(), window, cx| {
                    state.update(cx, |state, cx| {
                        state.day = Some(start);
                        state.focus.focus(window, cx);
                        cx.notify();
                    });
                    popover.update(cx, |_, cx| cx.notify());
                });
                body.children(
                    [
                        ("today", self.today),
                        ("tomorrow", self.today + Days::new(1)),
                    ]
                    .map(|(label, day)| {
                        let button = self
                            .row(label, self.current == Some(day), cx)
                            .debug_selector(move || format!("row-date-{label}"))
                            .child(left_aligned_button_content(TaskDate {
                                kind: match self.kind {
                                    PlanningKind::Scheduled => DateKind::Scheduled,
                                    PlanningKind::Deadline => DateKind::Deadline,
                                },
                                row: usize::MAX,
                                date: day,
                                time: None,
                                matching_view: None,
                                active: false,
                                today: self.today,
                                due_soon_days: 0,
                                locale: self.locale,
                                palette: self.palette,
                                preset: Some(label),
                            }));
                        date_choice(label.into(), button, &pick, Some(day))
                    }),
                )
                .child(date_choice(
                    "pick-date".into(),
                    self.row("pick-date", false, cx)
                        .debug_selector(|| "row-date-pick".into())
                        .child(left_aligned_button_content(
                            date_label(glyph_name, pick_date, self.palette)
                                .debug_selector(|| "date-option-pick".into()),
                        )),
                    &open_calendar,
                    (),
                ))
                .when(self.current.is_some(), |body| {
                    body.child(date_choice(
                        "clear-date".into(),
                        self.row("clear-date", false, cx)
                            .debug_selector(|| "row-date-clear".into())
                            .child(left_aligned_button_content(
                                date_label(glyph_name, clear, self.palette)
                                    .debug_selector(|| "date-option-clear".into())
                                    .pr(px(4.))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(rgb(self.palette.faint))
                                    .rounded(Tokens::RADIUS_SM),
                            )),
                        &pick,
                        None,
                    ))
                })
            })
    }

    fn row(&self, id: &'static str, selected: bool, cx: &App) -> Button {
        let p = self.palette;
        Button::new(id)
            .xsmall()
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(rgb(p.ink).into())
                    .hover(if selected {
                        mix(p.selected, p.blue, 0.06).into()
                    } else {
                        rgb(p.hover).into()
                    }),
            )
            .when(selected, |el| el.bg(rgb(p.selected)))
            .w_full()
            .h(px(28.))
            .px(px(8.))
            .rounded(Tokens::RADIUS_SM)
    }

    fn calendar(
        &self,
        day: NaiveDate,
        state: gpui::Entity<CalendarState>,
        pick: EventHandler<Option<NaiveDate>>,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let locale = self.locale;
        let p = self.palette;
        let first = day.with_day(1).unwrap_or(day);
        let offset = first.weekday().num_days_from_sunday();
        let focus = state.read(cx).focus.clone();
        let navigate = |step: i64| {
            let state = state.clone();
            move |cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.day = Some(
                        day.checked_add_signed(chrono::TimeDelta::days(step))
                            .unwrap_or(day),
                    );
                    cx.notify();
                });
                cx.stop_propagation();
            }
        };
        let pick_enter = pick.clone();
        let choose_month = |previous: bool| {
            let state = state.clone();
            let key = if previous {
                "calendar-previous-month"
            } else {
                "calendar-next-month"
            };
            let change_month = EventHandler::new(move |(), _, cx| {
                state.update(cx, |state, cx| {
                    let target = if previous {
                        day.checked_sub_months(Months::new(1))
                    } else {
                        day.checked_add_months(Months::new(1))
                    };
                    state.day = Some(target.unwrap_or(day));
                    cx.notify();
                });
            });
            let button = Button::new(key)
                .xsmall()
                .ghost()
                .size(px(28.))
                .accessibility_label(locale.text(key))
                .child(glyph(
                    if previous {
                        "icons/chevron-left.svg"
                    } else {
                        "icons/chevron-right.svg"
                    },
                    14.,
                    p.muted,
                ));
            date_choice(key.into(), button, &change_month, ())
        };
        let previous_day = navigate(-1);
        let next_day = navigate(1);
        let previous_week = navigate(-7);
        let next_week = navigate(7);
        let focused = focus.is_focused(window);
        let current = self.current;
        let today = self.today;
        div()
            .id("task-calendar")
            .debug_selector(|| "task-planning-calendar".into())
            .w(px(224.))
            .track_focus(&focus)
            .key_context(CALENDAR_CONTEXT)
            .on_action(move |_: &PreviousDay, _, cx| previous_day(cx))
            .on_action(move |_: &NextDay, _, cx| next_day(cx))
            .on_action(move |_: &PreviousWeek, _, cx| previous_week(cx))
            .on_action(move |_: &NextWeek, _, cx| next_week(cx))
            .on_action(move |_: &PickDay, window, cx| pick_enter.emit(Some(day), window, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(choose_month(true))
                    .child(
                        div()
                            .text_size(Tokens::TEXT_BODY)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(locale.month(day)),
                    )
                    .child(choose_month(false)),
            )
            .child(div().flex().children((0..7).map(|index| {
                div()
                    .flex()
                    .justify_center()
                    .w(px(32.))
                    .text_size(Tokens::TEXT_SMALL)
                    .text_color(rgb(p.muted))
                    .child(locale.weekday_short((index + 6) % 7 + 1))
            })))
            .children((0..6).filter_map(|week| {
                let dates = (0..7)
                    .map(|index| {
                        first
                            .checked_add_signed(chrono::TimeDelta::days(
                                i64::from(week * 7 + index) - i64::from(offset),
                            ))
                            .filter(|date| date.month() == first.month())
                    })
                    .collect::<Vec<_>>();
                dates.iter().any(Option::is_some).then(|| {
                    div().flex().children(dates.into_iter().map(|date| {
                        div()
                            .w(px(32.))
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(date, |el, date| {
                                el.child(date_choice(
                                    ("calendar-day-choice", date.day() as usize).into(),
                                    Button::new(("calendar-day", date.day() as usize))
                                        .xsmall()
                                        .ghost()
                                        .size(px(28.))
                                        .px_0()
                                        .accessibility_label(locale.full_date(date))
                                        .label(date.day().to_string())
                                        .when(current == Some(date), |el| el.bg(rgb(p.selected)))
                                        .when(date == today, |el| {
                                            el.border_1().border_color(rgb(p.blue))
                                        })
                                        .when(focused && date == day, |el| el.bg(rgb(p.blue_tint))),
                                    &pick,
                                    Some(date),
                                ))
                            })
                    }))
                })
            }))
    }
}

fn date_choice<T: Clone + 'static>(
    id: ElementId,
    button: Button,
    handler: &EventHandler<T>,
    value: T,
) -> impl IntoElement + use<T> {
    div()
        .id(ElementId::NamedChild(id.into(), "date-choice".into()))
        .key_context(DATE_CHOICE_CONTEXT)
        .on_action(handler.listener::<ActivateDateChoice>(value.clone()))
        .child(button.on_click(handler.listener(value)))
}

fn date_label(icon: &'static str, label: String, p: Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(Tokens::SPACE_4)
        .text_size(Tokens::TEXT_SMALL)
        .text_color(rgb(p.muted))
        .child(glyph(icon, 10., p.muted))
        .child(label)
}
