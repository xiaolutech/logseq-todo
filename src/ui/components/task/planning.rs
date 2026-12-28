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
const DATE_PRESET_CONTEXT: &str = "TaskDatePreset";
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
actions!(task_date_preset, [PresetUp, PresetDown, PresetChoose]);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", ActivateDateChoice, Some(DATE_CHOICE_CONTEXT)),
        KeyBinding::new("space", ActivateDateChoice, Some(DATE_CHOICE_CONTEXT)),
        KeyBinding::new("left", PreviousDay, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("right", NextDay, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("up", PreviousWeek, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("down", NextWeek, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("enter", PickDay, Some(CALENDAR_CONTEXT)),
        KeyBinding::new("up", PresetUp, Some(DATE_PRESET_CONTEXT)),
        KeyBinding::new("down", PresetDown, Some(DATE_PRESET_CONTEXT)),
        KeyBinding::new("enter", PresetChoose, Some(DATE_PRESET_CONTEXT)),
    ]);
}

/// A preset row of a planning date picker, shared by the popover list and the row context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DatePreset {
    Today,
    Tomorrow,
    PickDate,
    Clear,
}

/// One selectable preset for a task's planning date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DateOption {
    pub preset: DatePreset,
    /// The day a preset writes; `None` for the calendar way in and for Clear.
    pub day: Option<NaiveDate>,
    pub checked: bool,
}

impl DatePreset {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Tomorrow => "tomorrow",
            Self::PickDate => "pick-date",
            Self::Clear => "clear-date",
        }
    }

    pub(super) fn debug_id(self) -> &'static str {
        match self {
            Self::Today => "row-date-today",
            Self::Tomorrow => "row-date-tomorrow",
            Self::PickDate => "row-date-pick",
            Self::Clear => "row-date-clear",
        }
    }

    pub(super) fn label(self, locale: Locale) -> String {
        locale.text(self.key())
    }
}

/// The preset choices one planning date picker offers: Today, Tomorrow, the calendar and Clear
/// when a date is set.
pub(super) fn date_options(current: Option<NaiveDate>, today: NaiveDate) -> Vec<DateOption> {
    let tomorrow = today.checked_add_days(Days::new(1));
    let mut options = vec![
        DateOption {
            preset: DatePreset::Today,
            day: Some(today),
            checked: current == Some(today),
        },
        DateOption {
            preset: DatePreset::Tomorrow,
            day: tomorrow,
            checked: tomorrow.is_some() && current == tomorrow,
        },
        DateOption {
            preset: DatePreset::PickDate,
            day: None,
            checked: false,
        },
    ];
    if current.is_some() {
        options.push(DateOption {
            preset: DatePreset::Clear,
            day: None,
            checked: false,
        });
    }
    options
}

/// The preset the keyboard cursor starts on: the current day when it is one of the presets, the
/// calendar row for another written date, and Today when the task has no date yet.
fn initial_preset(current: Option<NaiveDate>, today: NaiveDate) -> usize {
    let options = date_options(current, today);
    if let Some(index) = options.iter().position(|option| option.checked) {
        return index;
    }
    let wanted = if current.is_some() {
        DatePreset::PickDate
    } else {
        DatePreset::Today
    };
    options
        .iter()
        .position(|option| option.preset == wanted)
        .unwrap_or(0)
}

struct CalendarState {
    day: Option<NaiveDate>,
    /// Cursor over the preset rows while `day` is None.
    preset: usize,
    focus: FocusHandle,
    /// Whether a controlled popover was open on the previous render, so a fresh open resets the
    /// transient state even when the host opens it without an announced `on_open_change`.
    controlled_open: bool,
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
    /// Open a date picker straight into its calendar rather than the preset list.
    pub open_calendar: bool,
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
                preset: 0,
                focus: cx.focus_handle(),
                controlled_open: false,
            },
        );
        let focus = state.read(cx).focus.clone();
        let start_preset = initial_preset(self.current, self.today);
        let start_calendar = self
            .open_calendar
            .then(|| self.current.unwrap_or(self.today));
        // `PopoverState::sync_open` for a controlled popover does not call `on_open_change`; reset
        // the transient state on the false -> true edge here, where the host's open flag is read.
        if let Some(open) = self.open {
            state.update(cx, |state, _| {
                if open && !state.controlled_open {
                    state.day = start_calendar;
                    state.preset = start_preset;
                } else if !open {
                    state.day = None;
                }
                state.controlled_open = open;
            });
        }
        let state_for_open = state.clone();
        let on_open_change = self.on_open_change.clone();
        let popover = Popover::new(self.id.clone())
            .trigger(trigger)
            .anchor(match anchor {
                DateAnchor::Icon => Anchor::TopRight,
                DateAnchor::Tag(_) => Anchor::TopLeft,
            })
            .offset(MENU_GAP)
            .track_focus(&focus)
            .appearance(false);
        let popover = match self.open {
            Some(open) => popover.open(open),
            None => popover,
        };
        popover
            .on_open_change(move |open, window, cx| {
                if *open {
                    state_for_open.update(cx, |state, _| {
                        state.day = None;
                        state.preset = start_preset;
                    });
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
                    return body
                        .child(self.calendar(day, state.clone(), pick.clone(), window, cx))
                        .into_any_element();
                }
                let glyph_name = match self.kind {
                    PlanningKind::Scheduled => "icons/calendar.svg",
                    PlanningKind::Deadline => "icons/flag.svg",
                };
                let clear = self.locale.text("clear-date");
                let start = self.current.unwrap_or(self.today);
                let open_state = state.clone();
                let open_popover = popover.clone();
                let open_calendar = EventHandler::new(move |(), window, cx| {
                    open_state.update(cx, |state, cx| {
                        state.day = Some(start);
                        state.focus.focus(window, cx);
                        cx.notify();
                    });
                    open_popover.update(cx, |_, cx| cx.notify());
                });
                let options = date_options(self.current, self.today);
                let count = options.len();
                let preset = state.read(cx).preset.min(count.saturating_sub(1));
                let focus = state.read(cx).focus.clone();
                let choose_preset = {
                    let options = options.clone();
                    let pick = pick.clone();
                    let open_calendar = open_calendar.clone();
                    EventHandler::new(move |index: usize, window, cx| {
                        let Some(option) = options.get(index).copied() else {
                            return;
                        };
                        match option.preset {
                            DatePreset::PickDate => open_calendar.emit((), window, cx),
                            DatePreset::Clear => pick.emit(None, window, cx),
                            DatePreset::Today | DatePreset::Tomorrow => {
                                pick.emit(option.day, window, cx)
                            }
                        }
                    })
                };
                let navigate = |step: usize| {
                    let state = state.clone();
                    let popover = popover.clone();
                    move |cx: &mut App| {
                        state.update(cx, |state, _| {
                            state.preset = (state.preset + step) % count;
                        });
                        popover.update(cx, |_, cx| cx.notify());
                    }
                };
                let previous = navigate(count.saturating_sub(1));
                let next = navigate(1);
                let choose_state = state.clone();
                let kind = match self.kind {
                    PlanningKind::Scheduled => DateKind::Scheduled,
                    PlanningKind::Deadline => DateKind::Deadline,
                };
                let rows = options.into_iter().enumerate().map(|(index, option)| {
                    let id = option.preset.key();
                    let row_debug = option.preset.debug_id();
                    let row = self
                        .row(id, option.checked, cx)
                        .debug_selector(move || row_debug.into())
                        .when(preset == index && !option.checked, |el| {
                            el.bg(rgb(self.palette.hover))
                        });
                    match option.preset {
                        DatePreset::Today | DatePreset::Tomorrow => {
                            let button = row.child(left_aligned_button_content(TaskDate {
                                kind,
                                row: usize::MAX,
                                date: option.day.unwrap_or(self.today),
                                time: None,
                                matching_view: None,
                                active: false,
                                today: self.today,
                                due_soon_days: 0,
                                locale: self.locale,
                                palette: self.palette,
                                preset: Some(id),
                            }));
                            date_choice(id.into(), button, &pick, option.day)
                        }
                        DatePreset::PickDate => date_choice(
                            id.into(),
                            row.child(left_aligned_button_content(
                                date_label(glyph_name, self.locale.text("pick-date"), self.palette)
                                    .debug_selector(|| "date-option-pick".into()),
                            )),
                            &open_calendar,
                            (),
                        ),
                        DatePreset::Clear => date_choice(
                            id.into(),
                            row.child(left_aligned_button_content(
                                date_label(glyph_name, clear.clone(), self.palette)
                                    .debug_selector(|| "date-option-clear".into())
                                    .pr(px(4.))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(rgb(self.palette.faint))
                                    .rounded(Tokens::RADIUS_SM),
                            )),
                            &pick,
                            None,
                        ),
                    }
                });
                body.id(ElementId::NamedChild(
                    self.id.clone().into(),
                    "presets".into(),
                ))
                .track_focus(&focus)
                .key_context(DATE_PRESET_CONTEXT)
                .on_action(move |_: &PresetUp, _, cx| previous(cx))
                .on_action(move |_: &PresetDown, _, cx| next(cx))
                .on_action(move |_: &PresetChoose, window, cx| {
                    let index = choose_state.read(cx).preset.min(count.saturating_sub(1));
                    choose_preset.emit(index, window, cx);
                })
                .children(rows)
                .into_any_element()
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
) -> gpui::AnyElement {
    div()
        .id(ElementId::NamedChild(id.into(), "date-choice".into()))
        .key_context(DATE_CHOICE_CONTEXT)
        .on_action(handler.listener::<ActivateDateChoice>(value.clone()))
        .child(button.on_click(handler.listener(value)))
        .into_any_element()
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
