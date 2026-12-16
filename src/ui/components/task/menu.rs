use chrono::{Days, NaiveDate};
use gpui::{
    Anchor, App, Div, Entity, FocusHandle, KeyBinding, Role, Stateful, Window, actions, div,
    prelude::*, px, rgb,
};
use gpui_component::{
    Side, Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    calendar::{Calendar, CalendarEvent, CalendarState, Date},
    menu::{DropdownMenu, PopupMenuItem},
    popover::{Popover, PopoverState},
};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::{
    presentation::STATUS_ORDER,
    tasks::{Cadence, Repeat, RepeatUnit, status_group},
};

use super::TaskAction;
use super::marker::StatusPill;
use super::priority::priority_flag;
use crate::locale::Locale;
use crate::ui::day::{from_civil, to_civil};
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mix};
use crate::ui::widgets::glyph;

const PRIORITY_PICKER_CONTEXT: &str = "PriorityPicker";

const PRIORITIES: [Option<Priority>; 4] = [
    None,
    Some(Priority::A),
    Some(Priority::B),
    Some(Priority::C),
];

actions!(priority_picker, [MoveUp, MoveDown, Choose]);

const REPEAT_PICKER_CONTEXT: &str = "RepeatPicker";

/// Bind the keys the compact priority picker listens for. Called once at startup, next to
/// `gpui_component::init`.
pub(in crate::ui) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", MoveUp, Some(PRIORITY_PICKER_CONTEXT)),
        KeyBinding::new("down", MoveDown, Some(PRIORITY_PICKER_CONTEXT)),
        KeyBinding::new("enter", Choose, Some(PRIORITY_PICKER_CONTEXT)),
        KeyBinding::new("up", MoveUp, Some(REPEAT_PICKER_CONTEXT)),
        KeyBinding::new("down", MoveDown, Some(REPEAT_PICKER_CONTEXT)),
        KeyBinding::new("enter", Choose, Some(REPEAT_PICKER_CONTEXT)),
    ]);
}

#[cfg(test)]
pub(in crate::ui) fn task_menu_item(
    label: String,
    checked: bool,
    change: TaskAction,
    on_change: &EventHandler<TaskAction>,
) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .checked(checked)
        .on_click(on_change.listener(change))
}

pub(super) fn status_menu(
    status: TaskMarker,
    trigger: Button,
    palette: Palette,
    detail: bool,
    on_change: &EventHandler<TaskAction>,
) -> impl IntoElement + use<> {
    let on_change = on_change.clone();
    let anchor = if detail {
        Anchor::TopLeft
    } else {
        Anchor::TopRight
    };
    trigger.dropdown_menu_with_anchor(anchor, move |menu, _, _| {
        STATUS_ORDER
            .into_iter()
            .filter(|marker| detail || *marker != TaskMarker::Canceled)
            .fold(menu.check_side(Side::Right), |menu, marker| {
                let change = on_change.clone();
                menu.item(
                    PopupMenuItem::element(move |_, _| {
                        div()
                            .debug_selector(move || format!("status-choice-{}", marker.as_str()))
                            .child(StatusPill {
                                status: marker,
                                before: None,
                                enabled: false,
                                palette,
                                on_change: change.clone(),
                            })
                    })
                    .accessibility_label(marker.as_str())
                    .checked(status_group(status) == marker)
                    .on_click(on_change.listener(TaskAction::Status(marker))),
                )
            })
    })
}

pub(super) fn planning_menu(
    trigger: Button,
    kind: PlanningKind,
    current: Option<NaiveDate>,
    today: NaiveDate,
    locale: Locale,
    on_change: EventHandler<TaskAction>,
) -> impl IntoElement {
    let key = match kind {
        PlanningKind::Scheduled => "scheduled",
        PlanningKind::Deadline => "deadline",
    };
    Popover::new(key)
        .trigger(trigger)
        .anchor(Anchor::TopRight)
        .content(move |_, window, cx| {
            let popover = cx.entity().downgrade();
            let on_change = on_change.clone();
            let pick = EventHandler::new(move |day, window, cx| {
                if let Some(popover) = popover.upgrade() {
                    popover.update(cx, |state, cx| state.dismiss(window, cx));
                }
                if current != day {
                    on_change.emit(TaskAction::Planning(kind, day), window, cx);
                }
            });
            let calendar = window.use_keyed_state(
                (
                    "row-planning-calendar",
                    usize::from(kind == PlanningKind::Deadline),
                ),
                cx,
                |window, cx| {
                    let calendar = cx.new(|cx| {
                        let mut calendar = CalendarState::new(window, cx);
                        calendar.focus_handle = calendar.focus_handle.tab_stop(true);
                        calendar.set_date(Date::Single(current.map(to_civil)), window, cx);
                        calendar
                    });
                    let subscription = cx.subscribe_in(&calendar, window, {
                        let pick = pick.clone();
                        move |_, _, event, window, cx| {
                            if let CalendarEvent::Selected(Date::Single(day)) = event {
                                pick.emit(day.map(from_civil), window, cx);
                            }
                        }
                    });
                    (calendar, subscription)
                },
            );
            div()
                .debug_selector(|| "row-planning-menu".into())
                .flex()
                .items_start()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(
                            [("today", today), ("tomorrow", today + Days::new(1))]
                                .into_iter()
                                .map(|(label, day)| {
                                    div()
                                        .debug_selector(move || format!("row-date-{label}"))
                                        .child(
                                            Button::new(label)
                                                .small()
                                                .ghost()
                                                .label(locale.text(label))
                                                .on_click(pick.listener(Some(day))),
                                        )
                                }),
                        )
                        .when(current.is_some(), |el| {
                            el.child(
                                div().debug_selector(|| "row-date-clear".into()).child(
                                    Button::new("clear-date")
                                        .small()
                                        .ghost()
                                        .label(locale.text("clear-date"))
                                        .on_click(pick.listener(None)),
                                ),
                            )
                        }),
                )
                .child(Calendar::new(&calendar.read(cx).0).small().border_0().p_0())
        })
}

/// Keyboard selection and focus for one compact picker.
struct PriorityPickerState {
    selected: usize,
    focus: FocusHandle,
}

fn index_of(priority: Option<Priority>) -> usize {
    PRIORITIES
        .iter()
        .position(|choice| *choice == priority)
        .unwrap_or(0)
}

fn choice_label(priority: Option<Priority>, locale: Locale) -> String {
    match priority {
        Some(priority) => format!("{} {}", locale.text("priority"), priority.as_str()),
        None => format!(
            "{}: {}",
            locale.text("priority"),
            locale.text("no-priority")
        ),
    }
}

/// Opens A/B/C and "no priority" from `trigger` as a compact picker: the row's own flag marker,
/// no check column, and a tinted selection. It is a `Popover` rather than a `PopupMenu` because
/// the menu surface enforces a 128px minimum width, which leaves a wide empty strip after a
/// one-letter marker.
pub(super) fn priority_menu(
    priority: Option<Priority>,
    trigger: Button,
    key: usize,
    locale: Locale,
    on_change: &EventHandler<TaskAction>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let on_change = on_change.clone();
    let selected_index = index_of(priority);
    let state = window.use_keyed_state(("priority-picker", key), cx, move |_, cx| {
        PriorityPickerState {
            selected: selected_index,
            focus: cx.focus_handle(),
        }
    });
    let focus = state.read(cx).focus.clone();
    let state_for_open = state.clone();

    Popover::new(("priority-picker", key))
        .trigger(trigger)
        .appearance(false)
        .track_focus(&focus)
        .on_open_change(move |open, _, cx| {
            if *open {
                state_for_open.update(cx, |state, cx| {
                    state.selected = selected_index;
                    cx.notify();
                });
            }
        })
        .content(move |_, _, cx| {
            let palette = Palette::new(Theme::global(cx).is_dark());
            let selected = state.read(cx).selected;
            let popover = cx.entity();
            let on_change = on_change.clone();
            let state_for_choose = state.clone();
            let popover_for_choose = popover.clone();
            let on_change_for_choose = on_change.clone();

            div()
                .id("priority-picker-menu")
                .debug_selector(|| "priority-picker-menu".into())
                .w(px(43.))
                .p(px(3.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .rounded(Tokens::RADIUS_LG)
                .border_1()
                .border_color(rgb(palette.line))
                .bg(rgb(palette.canvas))
                .shadow_md()
                .track_focus(&focus)
                .key_context(PRIORITY_PICKER_CONTEXT)
                .on_action({
                    let state = state.clone();
                    let popover = popover.clone();
                    move |_: &MoveUp, _, cx| {
                        state.update(cx, |state, _| {
                            state.selected =
                                (state.selected + PRIORITIES.len() - 1) % PRIORITIES.len();
                        });
                        popover.update(cx, |_, cx| cx.notify());
                    }
                })
                .on_action({
                    let state = state.clone();
                    let popover = popover.clone();
                    move |_: &MoveDown, _, cx| {
                        state.update(cx, |state, _| {
                            state.selected = (state.selected + 1) % PRIORITIES.len();
                        });
                        popover.update(cx, |_, cx| cx.notify());
                    }
                })
                .on_action(move |_: &Choose, window, cx| {
                    let choice =
                        PRIORITIES[state_for_choose.read(cx).selected.min(PRIORITIES.len() - 1)];
                    on_change_for_choose.emit(TaskAction::Priority(choice), window, cx);
                    popover_for_choose.update(cx, |state, cx| state.dismiss(window, cx));
                })
                .children(PRIORITIES.into_iter().enumerate().map(|(index, choice)| {
                    let is_selected = index == selected;
                    let tone = choice.map_or(palette.faint, |priority| palette.priority(priority));
                    let popover = popover.clone();
                    let on_change = on_change.clone();
                    let label = choice_label(choice, locale);

                    div()
                        .id(("priority-choice", index))
                        .debug_selector(move || format!("priority-choice-{index}"))
                        .role(Role::MenuItem)
                        .aria_label(label)
                        .h(px(26.))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .px(Tokens::SPACE_6)
                        .rounded(Tokens::RADIUS_SM)
                        .when(is_selected, |el| el.bg(mix(palette.canvas, tone, 0.13)))
                        .when(!is_selected, |el| {
                            el.hover(|style| style.bg(rgb(palette.hover)))
                        })
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            on_change.emit(TaskAction::Priority(choice), window, cx);
                            popover.update(cx, |state, cx| state.dismiss(window, cx));
                        })
                        .child(match choice {
                            Some(priority) => priority_flag(priority, palette).into_any_element(),
                            None => div()
                                .flex()
                                .items_center()
                                .gap(Tokens::SPACE_2)
                                .text_size(Tokens::TEXT_SMALL)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(palette.faint))
                                .child("–")
                                .into_any_element(),
                        })
                }))
        })
}

/// The rhythms the menu offers before "custom": one step of each calendar unit Logseq has.
const RHYTHMS: [(u32, RepeatUnit); 4] = [
    (1, RepeatUnit::Day),
    (1, RepeatUnit::Week),
    (1, RepeatUnit::Month),
    (1, RepeatUnit::Year),
];

/// Everything the repeat picker needs, as one value: the control is opened from two places (the
/// row's menu and the details pane) and each passes the same seven facts anyway.
pub(super) struct RepeatMenu {
    /// The repetition the task has, which sets the cadence a pick keeps.
    pub current: Option<Repeat>,
    /// The field a choice is written to.
    pub kind: PlanningKind,
    pub key: usize,
    pub locale: Locale,
    pub on_pick: EventHandler<TaskAction>,
    /// Asked for when the reader wants a count the four rhythms cannot express.
    pub on_custom: EventHandler<RepeatPickerEvent>,
}

/// What the repeat picker asks the details pane for beyond a plain write.
#[derive(Clone, Copy)]
pub(in crate::ui) enum RepeatPickerEvent {
    /// Open the full editor, for a count the four rhythms do not offer.
    Custom,
}

/// Opens the four common rhythms from `trigger`, keeping the cadence the task already has.
///
/// The check marks the *rhythm*, not the whole rule: a task that repeats `.+1w` and is changed to
/// monthly becomes `.+1m`, because someone who chose "skip to the next" is not asking to be moved
/// back to "push on every completion" by picking a different unit. The trailing spelling says what
/// the choice would write, so the rule is never hidden.
pub(super) fn repeat_menu(
    menu: RepeatMenu,
    trigger: Button,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let RepeatMenu {
        current,
        kind,
        key,
        locale,
        on_pick,
        on_custom,
    } = menu;
    let cadence = current.map_or(Cadence::Once, |repeat| repeat.cadence);
    let selected = current.map(|repeat| (repeat.every.count, repeat.every.unit));
    let position = RHYTHMS
        .iter()
        .position(|rhythm| Some(*rhythm) == selected)
        .unwrap_or(0);
    let state =
        window.use_keyed_state(("repeat-picker", key), cx, move |_, cx| RepeatPickerState {
            selected: position,
            focus: cx.focus_handle(),
        });
    let focus = state.read(cx).focus.clone();
    let state_for_open = state.clone();

    Popover::new(("repeat-picker", key))
        .trigger(trigger)
        // Right-aligned under the field, which is the shape the prototype settled on: the field
        // is the last chip in the row, so a left-aligned menu either runs past the content
        // column or gets flipped by the window edge and lands beside the field instead of below
        // it. The named corner is the popover's own, and `TopRight` keeps it under the trigger.
        .anchor(Anchor::TopRight)
        .appearance(false)
        .track_focus(&focus)
        .on_open_change(move |open, _, cx| {
            if *open {
                state_for_open.update(cx, |state, cx| {
                    state.selected = position;
                    cx.notify();
                });
            }
        })
        .content(move |_, _, cx| {
            let selected = state.read(cx).selected;
            repeat_picker_body(
                PickerContext {
                    palette: Palette::new(Theme::global(cx).is_dark()),
                    locale,
                    cadence,
                    kind,
                },
                selected,
                state.clone(),
                focus.clone(),
                cx.entity(),
                on_pick.clone(),
                on_custom.clone(),
            )
        })
}

struct RepeatPickerState {
    selected: usize,
    focus: FocusHandle,
}

/// The picker body's fixed context: everything that does not change between one row of the menu
/// and the next.
struct PickerContext {
    palette: Palette,
    locale: Locale,
    cadence: Cadence,
    kind: PlanningKind,
}

impl PickerContext {
    /// The rhythm a row stands for, spelled and said in words.
    fn choice(&self, rhythm: (u32, RepeatUnit)) -> (Repeat, String, String) {
        let choice = Repeat::new(self.cadence, rhythm.0, rhythm.1);
        (choice, choice.spelling(), self.locale.repeat_rhythm(choice))
    }
}

/// Every row the picker offers, as an index a keystroke can land on.
///
/// The four rhythms come first, then the way into the editor and the way out. Keyboard selection
/// covers all six: a menu that only let arrows reach the rhythms left "自定义…" and "不重复"
/// mouse-only, which is the one part of this control a keyboard reader cannot reach.
const PICKER_ROWS: usize = RHYTHMS.len() + 2;
const CUSTOM_ROW: usize = RHYTHMS.len();
const NONE_ROW: usize = RHYTHMS.len() + 1;

/// The menu body, split out so the picker closure stays readable.
fn repeat_picker_body(
    context: PickerContext,
    selected: usize,
    state: Entity<RepeatPickerState>,
    focus: FocusHandle,
    popover: Entity<PopoverState>,
    on_pick: EventHandler<TaskAction>,
    on_custom: EventHandler<RepeatPickerEvent>,
) -> Stateful<Div> {
    let PickerContext {
        palette,
        locale,
        cadence,
        kind,
    } = context;
    // One way to take a row, shared by the click and the keystroke, so the two cannot diverge.
    let choose = {
        let on_pick = on_pick.clone();
        let on_custom = on_custom.clone();
        move |row: usize, window: &mut Window, cx: &mut App| match RHYTHMS.get(row) {
            Some(rhythm) => on_pick.emit(
                TaskAction::Repeat(kind, Some((cadence, rhythm.0, rhythm.1))),
                window,
                cx,
            ),
            None if row == CUSTOM_ROW => {
                on_custom.emit(RepeatPickerEvent::Custom, window, cx);
            }
            None => on_pick.emit(TaskAction::Repeat(kind, None), window, cx),
        }
    };
    let dismiss_on = {
        let popover = popover.clone();
        move |window: &mut Window, cx: &mut App| popover.update(cx, |s, cx| s.dismiss(window, cx))
    };
    let mut body = div()
        .id("repeat-picker-menu")
        .debug_selector(|| "repeat-picker-menu".into())
        .w(px(236.))
        .p(px(3.))
        .flex()
        .flex_col()
        .gap(px(1.))
        .rounded(Tokens::RADIUS_LG)
        .border_1()
        .border_color(rgb(palette.line))
        .bg(rgb(palette.canvas))
        .shadow_md()
        .track_focus(&focus)
        .key_context(REPEAT_PICKER_CONTEXT)
        .on_action({
            let state = state.clone();
            let popover = popover.clone();
            move |_: &MoveUp, _, cx| {
                state.update(cx, |state, _| {
                    state.selected = (state.selected + PICKER_ROWS - 1) % PICKER_ROWS;
                });
                popover.update(cx, |_, cx| cx.notify());
            }
        })
        .on_action({
            let state = state.clone();
            let popover = popover.clone();
            move |_: &MoveDown, _, cx| {
                state.update(cx, |state, _| {
                    state.selected = (state.selected + 1) % PICKER_ROWS;
                });
                popover.update(cx, |_, cx| cx.notify());
            }
        })
        .on_action({
            let state = state.clone();
            let choose = choose.clone();
            let dismiss = dismiss_on.clone();
            move |_: &Choose, window, cx| {
                let row = state.read(cx).selected.min(PICKER_ROWS - 1);
                choose(row, window, cx);
                dismiss(window, cx);
            }
        });
    for (index, rhythm) in RHYTHMS.into_iter().enumerate() {
        let is_selected = index == selected;
        let (_, spelling, label) = context.choice(rhythm);
        let choose = choose.clone();
        let dismiss = dismiss_on.clone();
        body = body.child(
            div()
                .id(("repeat-choice", index))
                .debug_selector(move || format!("repeat-choice-{index}"))
                .role(Role::MenuItem)
                .aria_label(format!("{label} {spelling}"))
                .h(px(28.))
                .w_full()
                .flex()
                .items_center()
                .gap(Tokens::SPACE_6)
                .px(Tokens::SPACE_6)
                .rounded(Tokens::RADIUS_SM)
                .when(is_selected, |el| el.bg(rgb(palette.blue_tint)))
                .when(!is_selected, |el| {
                    el.hover(|style| style.bg(rgb(palette.hover)))
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    choose(index, window, cx);
                    dismiss(window, cx);
                })
                .child(div().w(px(12.)).flex().text_color(rgb(palette.blue)).child(
                    if is_selected {
                        glyph("icons/check.svg", 11., palette.blue).into_any_element()
                    } else {
                        div().into_any_element()
                    },
                ))
                .child(div().text_size(Tokens::TEXT_BODY_MEDIUM).child(label))
                .child(
                    div()
                        .ml_auto()
                        .text_size(Tokens::TEXT_XSMALL)
                        .text_color(rgb(if is_selected {
                            palette.blue
                        } else {
                            palette.faint
                        }))
                        .child(spelling),
                ),
        );
    }
    // The three behaviours and the way out live behind two trailing rows, so the menu stays four
    // rhythms plus one way in and one way out.
    let is_selected = selected == CUSTOM_ROW;
    let choose_custom = choose.clone();
    let dismiss_custom = dismiss_on.clone();
    body = body
        .child(div().h(px(1.)).mx_1().bg(rgb(palette.line)))
        .child(
            div()
                .id("repeat-custom")
                .debug_selector(|| "repeat-custom".into())
                .role(Role::MenuItem)
                .aria_label(locale.text("repeat-custom"))
                .h(px(28.))
                .w_full()
                .flex()
                .items_center()
                .gap(Tokens::SPACE_6)
                .px(Tokens::SPACE_6)
                .rounded(Tokens::RADIUS_SM)
                .when(is_selected, |el| el.bg(rgb(palette.blue_tint)))
                .when(!is_selected, |el| {
                    el.hover(|style| style.bg(rgb(palette.hover)))
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    choose_custom(CUSTOM_ROW, window, cx);
                    dismiss_custom(window, cx);
                })
                .child(div().w(px(12.)))
                .child(
                    div()
                        .text_size(Tokens::TEXT_BODY_MEDIUM)
                        .child(locale.text("repeat-custom")),
                ),
        );
    let is_selected = selected == NONE_ROW;
    let choose_none = choose;
    let dismiss_none = dismiss_on;
    body.child(
        div()
            .id("repeat-none")
            .debug_selector(|| "repeat-none".into())
            .role(Role::MenuItem)
            .aria_label(locale.text("repeat-remove"))
            .h(px(28.))
            .w_full()
            .flex()
            .items_center()
            .gap(Tokens::SPACE_6)
            .px(Tokens::SPACE_6)
            .rounded(Tokens::RADIUS_SM)
            .when(is_selected, |el| el.bg(rgb(palette.blue_tint)))
            .when(!is_selected, |el| {
                el.hover(|style| style.bg(rgb(palette.hover)))
            })
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                choose_none(NONE_ROW, window, cx);
                dismiss_none(window, cx);
            })
            .child(div().w(px(12.)))
            .child(
                div()
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .text_color(rgb(palette.muted))
                    .child(locale.text("repeat-remove")),
            ),
    )
}
