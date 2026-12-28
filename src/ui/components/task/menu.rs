use chrono::NaiveDate;
use gpui::{
    Anchor, AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, KeyBinding, MouseButton,
    Pixels, Role, Stateful, Window, actions, div, prelude::*, px, rgb,
};
use gpui_component::{
    Theme,
    button::Button,
    menu::{PopupMenu, PopupMenuItem},
    popover::{Popover, PopoverState},
};
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use logseq_todo::tasks::{Cadence, Repeat, RepeatUnit, status_group};

use super::marker::StatusPill;
use super::planning::{DatePreset, date_options};
use super::priority::{priority_flag, priority_ghost};
use super::row::TaskRowEvent;
use super::{PickerKey, RowPicker, TaskAction};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mix};
use crate::ui::widgets::glyph;
use crate::ui::workflow::StatusOptions;

const TASK_PICKER_CONTEXT: &str = "TaskPicker";
const MENU_PADDING: Pixels = px(5.);
const MENU_ROW_PADDING: Pixels = px(8.);
pub(super) const MENU_ITEM_INSET: Pixels = px(14.);
pub(super) const MENU_GAP: Pixels = px(4.);

const PRIORITIES: [Option<Priority>; 4] = [
    Some(Priority::A),
    Some(Priority::B),
    Some(Priority::C),
    None,
];

/// The status choices one task offers, in menu order, with the current one marked.
pub(super) struct StatusChoices {
    pub markers: Vec<TaskMarker>,
    pub current: TaskMarker,
}

impl StatusChoices {
    pub(super) fn for_status(status: TaskMarker, options: StatusOptions) -> Self {
        Self {
            markers: options.workflow.choices(status, options.show_waiting),
            current: status_group(status),
        }
    }

    pub(super) fn selected(&self) -> Option<usize> {
        self.markers
            .iter()
            .position(|marker| *marker == self.current)
    }
}

/// One priority choice, labelled and checked against the task's current priority.
pub(super) struct PriorityChoice {
    pub value: Option<Priority>,
    pub label: String,
    pub checked: bool,
}

pub(super) fn priority_choices(priority: Option<Priority>, locale: Locale) -> Vec<PriorityChoice> {
    PRIORITIES
        .into_iter()
        .map(|value| PriorityChoice {
            value,
            label: choice_label(value, locale),
            checked: value == priority,
        })
        .collect()
}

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

#[allow(clippy::too_many_arguments)]
pub(super) fn status_menu(
    status: TaskMarker,
    trigger: Button,
    key: usize,
    options: StatusOptions,
    palette: Palette,
    on_change: &EventHandler<TaskAction>,
    open: Option<bool>,
    on_open_change: Option<EventHandler<bool>>,
    mouse_button: MouseButton,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let status_choices = StatusChoices::for_status(status, options);
    let selected = status_choices.selected();
    let markers = status_choices.markers;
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
                        next: None,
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
            anchor: Anchor::TopLeft,
            inset: MENU_ITEM_INSET,
            palette,
            selected,
            choices,
            mouse_button,
        },
        trigger,
        on_change,
        open,
        on_open_change,
        window,
        cx,
    )
}

struct PickerState {
    cursor: usize,
    focus: FocusHandle,
    /// Whether a controlled popover was open on the previous render, so a fresh open resets the
    /// cursor even when the host opens it without an announced `on_open_change`.
    controlled_open: bool,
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
    mouse_button: MouseButton,
}

pub(super) fn menu_surface(palette: Palette) -> Div {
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

pub(super) fn left_aligned_button_content(content: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_start()
        .child(content)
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
    open: Option<bool>,
    on_open_change: Option<EventHandler<bool>>,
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
        mouse_button,
    } = picker;
    let initial = selected.unwrap_or(0);
    let state_key = ElementId::NamedChild(id.clone().into(), "cursor".into());
    let state = window.use_keyed_state(state_key, cx, move |_, cx| PickerState {
        cursor: initial,
        focus: cx.focus_handle(),
        controlled_open: false,
    });
    let focus = state.read(cx).focus.clone();
    // A controlled popover opened by the host does not fire `on_open_change`; reset the cursor
    // on the false -> true edge here, where the host's open flag is read.
    if let Some(open) = open {
        state.update(cx, |state, _| {
            if open && !state.controlled_open {
                state.cursor = initial;
            }
            state.controlled_open = open;
        });
    }
    let state_for_open = state.clone();
    let on_change = on_change.clone();
    let popover = Popover::new(id)
        .trigger(trigger)
        .anchor(anchor)
        .offset(MENU_GAP)
        .appearance(false)
        .mouse_button(mouse_button)
        .track_focus(&focus);
    // Only a picker the host drives sets `open`: an uncontrolled picker keeps its own state.
    let popover = match open {
        Some(open) => popover.open(open),
        None => popover,
    };
    popover
        .on_open_change(move |is_open, window, cx| {
            if *is_open {
                state_for_open.update(cx, |state, _| state.cursor = initial);
            }
            if let Some(handler) = &on_open_change {
                handler.emit(*is_open, window, cx);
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
                .debug_selector(|| "task-picker-surface".into())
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

/// Everything the row's right-click menu shows, snapshotted at render time.
pub(super) struct RowMenu {
    pub status: TaskMarker,
    pub status_options: StatusOptions,
    pub priority: Option<Priority>,
    pub scheduled: Option<NaiveDate>,
    pub deadline: Option<NaiveDate>,
    pub today: NaiveDate,
    pub locale: Locale,
    pub editable: bool,
    pub on_event: EventHandler<TaskRowEvent>,
}

/// Fill the row's right-click menu: the same status, priority, date, edit and open actions as the
/// row's controls and keyboard shortcuts, with the current values checked.
pub(super) fn row_context_menu(
    row: RowMenu,
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let RowMenu {
        status,
        status_options,
        priority,
        scheduled,
        deadline,
        today,
        locale,
        editable,
        on_event,
    } = row;
    let status_events = on_event.clone();
    let menu = menu.submenu(
        locale.with_key(locale.text("status"), "s"),
        window,
        cx,
        move |menu, _, _| {
            let choices = StatusChoices::for_status(status, status_options);
            choices.markers.into_iter().fold(menu, |menu, marker| {
                let handler = status_events.clone();
                menu.item(
                    PopupMenuItem::new(marker.as_str())
                        .checked(marker == choices.current)
                        .disabled(!editable)
                        .on_click(move |_, window, cx| {
                            handler.emit(TaskRowEvent::Edit(TaskAction::Status(marker)), window, cx)
                        }),
                )
            })
        },
    );
    let priority_events = on_event.clone();
    let menu = menu.submenu(
        locale.with_key(locale.text("priority"), "p"),
        window,
        cx,
        move |menu, _, _| {
            priority_choices(priority, locale)
                .into_iter()
                .fold(menu, |menu, choice| {
                    let handler = priority_events.clone();
                    menu.item(
                        PopupMenuItem::new(choice.label)
                            .checked(choice.checked)
                            .disabled(!editable)
                            .on_click(move |_, window, cx| {
                                handler.emit(
                                    TaskRowEvent::Edit(TaskAction::Priority(choice.value)),
                                    window,
                                    cx,
                                )
                            }),
                    )
                })
        },
    );
    let menu = date_submenu(
        menu,
        locale.with_key(locale.text("scheduled"), "t"),
        RowPicker::Scheduled,
        PlanningKind::Scheduled,
        scheduled,
        today,
        locale,
        editable,
        on_event.clone(),
        window,
        cx,
    );
    let menu = date_submenu(
        menu,
        locale.with_key(locale.text("deadline"), "u"),
        RowPicker::Deadline,
        PlanningKind::Deadline,
        deadline,
        today,
        locale,
        editable,
        on_event.clone(),
        window,
        cx,
    );
    let select = on_event.clone();
    let open = on_event.clone();
    let complete = on_event;
    menu.separator()
        .item(
            PopupMenuItem::new(locale.with_key(locale.text("edit-task"), "e"))
                .on_click(move |_, window, cx| select.emit(TaskRowEvent::Select, window, cx)),
        )
        .item(
            PopupMenuItem::new(locale.with_key(locale.text("open-in-logseq"), "o"))
                .on_click(move |_, window, cx| open.emit(TaskRowEvent::OpenInLogseq, window, cx)),
        )
        .item(
            PopupMenuItem::new(locale.with_key(locale.text("shortcut-complete"), "x"))
                .disabled(!editable)
                .on_click(move |_, window, cx| {
                    complete.emit(TaskRowEvent::Activate(TaskAction::Complete), window, cx)
                }),
        )
}

/// One planning date's submenu: today, tomorrow, the calendar picker and clear.
#[allow(clippy::too_many_arguments)]
fn date_submenu(
    menu: PopupMenu,
    label: String,
    picker: RowPicker,
    kind: PlanningKind,
    current: Option<NaiveDate>,
    today: NaiveDate,
    locale: Locale,
    editable: bool,
    on_event: EventHandler<TaskRowEvent>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    menu.submenu(label, window, cx, move |menu, _, _| {
        let planning = |day: Option<NaiveDate>| {
            let handler = on_event.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                handler.emit(
                    TaskRowEvent::Edit(TaskAction::Planning(kind, day)),
                    window,
                    cx,
                );
            }
        };
        date_options(current, today)
            .into_iter()
            .fold(menu, |menu, option| match option.preset {
                DatePreset::PickDate => {
                    let pick = on_event.clone();
                    menu.item(
                        PopupMenuItem::new(locale.text("pick-date"))
                            .disabled(!editable)
                            .on_click(move |_, window, cx| {
                                pick.emit(TaskRowEvent::PickDate(picker), window, cx)
                            }),
                    )
                }
                DatePreset::Today | DatePreset::Tomorrow | DatePreset::Clear => menu.item(
                    PopupMenuItem::new(option.preset.label(locale))
                        .checked(option.checked)
                        .disabled(!editable)
                        .on_click(planning(option.day)),
                ),
            })
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn priority_menu(
    priority: Option<Priority>,
    trigger: Button,
    key: PickerKey,
    locale: Locale,
    on_change: &EventHandler<TaskAction>,
    open: Option<bool>,
    on_open_change: Option<EventHandler<bool>>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let palette = Palette::new(Theme::global(cx).is_dark());
    let selected = priority_choices(priority, locale)
        .iter()
        .position(|choice| choice.checked);
    let choices = move || {
        priority_choices(priority, locale)
            .into_iter()
            .map(|choice| MenuChoice {
                label: choice.label,
                action: TaskAction::Priority(choice.value),
                content: div()
                    .debug_selector(move || {
                        choice.value.map_or_else(
                            || "priority-choice-none".into(),
                            |priority| format!("priority-choice-{}", priority.as_str()),
                        )
                    })
                    .child(match choice.value {
                        Some(priority) => priority_flag(priority, palette).into_any_element(),
                        None => priority_ghost(palette).into_any_element(),
                    })
                    .into_any_element(),
            })
            .collect()
    };
    // The row's flag sits at the far right end of the row, so its menu opens leftwards from the
    // trigger's right edge; the detail chip sits inline and keeps its left alignment.
    let detail = key.is_detail();
    task_picker(
        Picker {
            id: key.element_id("priority-picker"),
            anchor: if detail {
                Anchor::TopLeft
            } else {
                Anchor::TopRight
            },
            inset: if detail {
                MENU_ITEM_INSET - px(5.)
            } else {
                px(0.)
            },
            palette,
            selected,
            choices,
            mouse_button: MouseButton::Left,
        },
        trigger,
        on_change,
        open,
        on_open_change,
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
