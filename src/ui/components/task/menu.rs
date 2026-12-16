use chrono::{Days, NaiveDate};
use gpui::{
    Anchor, AnyElement, App, Div, ElementId, Entity, FocusHandle, KeyBinding, Pixels, Role,
    Stateful, Window, actions, div, prelude::*, px, rgb,
};
#[cfg(test)]
use gpui_component::menu::PopupMenuItem;
use gpui_component::{
    Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    calendar::{Calendar, CalendarEvent, CalendarState, Date},
    popover::{Popover, PopoverState},
};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::{
    presentation::STATUS_ORDER,
    tasks::{Cadence, Repeat, RepeatUnit, status_group},
};

use super::TaskAction;
use super::marker::StatusPill;
use super::priority::{priority_flag, priority_ghost};
use crate::locale::Locale;
use crate::ui::day::{from_civil, to_civil};
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mix};
use crate::ui::widgets::glyph;

const TASK_PICKER_CONTEXT: &str = "TaskPicker";
const MENU_PADDING: Pixels = px(5.);
const MENU_ROW_PADDING: Pixels = px(8.);
const MENU_ITEM_INSET: Pixels = px(14.);
const MENU_GAP: Pixels = px(4.);

const PRIORITIES: [Option<Priority>; 4] = [
    Some(Priority::A),
    Some(Priority::B),
    Some(Priority::C),
    None,
];

actions!(priority_picker, [MoveUp, MoveDown, Choose]);

const REPEAT_PICKER_CONTEXT: &str = "RepeatPicker";

/// Bind the keys the compact priority picker listens for. Called once at startup, next to
/// `gpui_component::init`.
pub(in crate::ui) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", MoveUp, Some(TASK_PICKER_CONTEXT)),
        KeyBinding::new("down", MoveDown, Some(TASK_PICKER_CONTEXT)),
        KeyBinding::new("enter", Choose, Some(TASK_PICKER_CONTEXT)),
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

pub(super) enum StatusMenuAnchor {
    Row(usize),
    Detail,
}

pub(super) fn status_menu(
    status: TaskMarker,
    trigger: Button,
    placement: StatusMenuAnchor,
    palette: Palette,
    on_change: &EventHandler<TaskAction>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let (key, detail) = match placement {
        StatusMenuAnchor::Row(key) => (key, false),
        StatusMenuAnchor::Detail => (usize::MAX, true),
    };
    let markers: Vec<_> = STATUS_ORDER
        .into_iter()
        .filter(|marker| detail || *marker != TaskMarker::Canceled)
        .collect();
    let selected = markers
        .iter()
        .position(|marker| *marker == status_group(status));
    let change = on_change.clone();
    let choices = move || {
        markers
            .iter()
            .copied()
            .map(|marker| MenuChoice {
                label: marker.as_str().into(),
                action: TaskAction::Status(marker),
                content: div()
                    .debug_selector(move || format!("status-choice-{}", marker.as_str()))
                    .child(StatusPill {
                        status: marker,
                        before: None,
                        enabled: false,
                        palette,
                        on_change: change.clone(),
                    })
                    .into_any_element(),
            })
            .collect()
    };
    task_picker(
        Picker {
            id: ("status-picker", key).into(),
            anchor: if detail {
                Anchor::TopLeft
            } else {
                Anchor::TopRight
            },
            inset: if detail { MENU_ITEM_INSET } else { px(0.) },
            palette,
            selected,
            choices,
        },
        trigger,
        on_change,
        window,
        cx,
    )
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

struct PickerState {
    cursor: usize,
    focus: FocusHandle,
}

struct MenuChoice {
    label: String,
    action: TaskAction,
    content: AnyElement,
}

struct Picker<C> {
    id: ElementId,
    anchor: Anchor,
    inset: Pixels,
    palette: Palette,
    selected: Option<usize>,
    choices: C,
}

fn menu_surface(palette: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(MENU_PADDING)
        .rounded(Tokens::RADIUS_LG)
        .border_1()
        .border_color(rgb(palette.line))
        .bg(rgb(palette.canvas))
        .shadow_md()
}

fn menu_row(id: impl Into<ElementId>, current: bool, palette: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .w_full()
        .flex()
        .items_center()
        .px(MENU_ROW_PADDING)
        .rounded(Tokens::RADIUS_SM)
        .when(current, |el| el.bg(rgb(palette.selected)))
        .hover(move |style| {
            style.bg(if current {
                mix(palette.selected, palette.blue, 0.06)
            } else {
                rgb(palette.hover)
            })
        })
        .cursor_pointer()
}

fn task_picker(
    picker: Picker<impl Fn() -> Vec<MenuChoice> + 'static>,
    trigger: Button,
    on_change: &EventHandler<TaskAction>,
    window: &mut Window,
    cx: &mut App,
) -> Popover {
    let Picker {
        id,
        anchor,
        inset,
        palette,
        selected,
        choices,
    } = picker;
    let initial = selected.unwrap_or(0);
    let state_key = ElementId::NamedChild(id.clone().into(), "cursor".into());
    let state = window.use_keyed_state(state_key, cx, move |_, cx| PickerState {
        cursor: initial,
        focus: cx.focus_handle(),
    });
    let focus = state.read(cx).focus.clone();
    let state_for_open = state.clone();
    let on_change = on_change.clone();
    Popover::new(id)
        .trigger(trigger)
        .anchor(anchor)
        .offset(MENU_GAP)
        .appearance(false)
        .track_focus(&focus)
        .on_open_change(move |open, _, cx| {
            if *open {
                state_for_open.update(cx, |state, _| state.cursor = initial);
            }
        })
        .content(move |_, _, cx| {
            let choices = choices();
            let count = choices.len();
            let cursor = state.read(cx).cursor.min(count.saturating_sub(1));
            let action = choices.get(cursor).map(|choice| choice.action);
            let popover = cx.entity();
            let choose = {
                let popover = popover.clone();
                let on_change = on_change.clone();
                move |action, window: &mut Window, cx: &mut App| {
                    popover.update(cx, |state, cx| state.dismiss(window, cx));
                    on_change.emit(action, window, cx);
                }
            };
            let navigate = {
                let popover = popover.clone();
                let state = state.clone();
                move |step, cx: &mut App| {
                    state.update(cx, |state, _| state.cursor = (state.cursor + step) % count);
                    popover.update(cx, |_, cx| cx.notify());
                }
            };
            let navigate_up = navigate.clone();
            let choose_on_enter = choose.clone();
            menu_surface(palette)
                .id("task-picker-menu")
                .relative()
                .left(-inset)
                .track_focus(&focus)
                .key_context(TASK_PICKER_CONTEXT)
                .on_action(move |_: &MoveUp, _, cx| navigate_up(count - 1, cx))
                .on_action(move |_: &MoveDown, _, cx| navigate(1, cx))
                .on_action(move |_: &Choose, window, cx| {
                    if let Some(action) = action {
                        choose_on_enter(action, window, cx);
                    }
                })
                .children(choices.into_iter().enumerate().map(|(index, choice)| {
                    let choose = choose.clone();
                    menu_row(
                        ("task-picker-item", index),
                        selected == Some(index),
                        palette,
                    )
                    .when(cursor == index && selected != Some(index), |el| {
                        el.bg(rgb(palette.hover))
                    })
                    .role(Role::MenuItem)
                    .aria_label(choice.label)
                    .on_click(move |_, window, cx| choose(choice.action, window, cx))
                    .child(choice.content)
                }))
        })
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

pub(super) fn priority_menu(
    priority: Option<Priority>,
    trigger: Button,
    key: usize,
    locale: Locale,
    on_change: &EventHandler<TaskAction>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let palette = Palette::new(Theme::global(cx).is_dark());
    let choices = move || {
        PRIORITIES
            .into_iter()
            .map(|choice| MenuChoice {
                label: choice_label(choice, locale),
                action: TaskAction::Priority(choice),
                content: div()
                    .debug_selector(move || {
                        choice.map_or_else(
                            || "priority-choice-none".into(),
                            |priority| format!("priority-choice-{}", priority.as_str()),
                        )
                    })
                    .child(match choice {
                        Some(priority) => priority_flag(priority, palette).into_any_element(),
                        None => priority_ghost(palette).into_any_element(),
                    })
                    .into_any_element(),
            })
            .collect()
    };
    task_picker(
        Picker {
            id: ("priority-picker", key).into(),
            anchor: Anchor::TopLeft,
            inset: if key == usize::MAX {
                MENU_ITEM_INSET - px(5.)
            } else {
                MENU_ITEM_INSET
            },
            palette,
            selected: PRIORITIES.iter().position(|choice| *choice == priority),
            choices,
        },
        trigger,
        on_change,
        window,
        cx,
    )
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
