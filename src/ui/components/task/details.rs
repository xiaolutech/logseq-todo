use chrono::{Datelike, Days, NaiveDate};
use gpui::{
    App, Div, Entity, EntityInputHandler, FocusHandle, Focusable, FontWeight, IntoElement,
    MouseButton, RenderOnce, Window, div, prelude::*, px, relative, rgb,
};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DatePickerState, DateRangePreset},
    input::{RopeExt, Textarea, TextareaState},
};
use logseq_graph::document::{ContentSection, content_sections};
use logseq_todo::tasks::{BlockFold, Cadence, RepeatUnit, Task, TaskId};

use super::TaskAction;
use super::block_text::BlockText;
use super::fold::FoldToggle;
use super::marker::StatusCircle;
use super::menu::{RepeatMenu, RepeatPickerEvent, priority_menu, repeat_menu, status_menu};
use super::outline::{OutlineRow, TaskOutline};
use super::priority::{priority_flag, priority_ghost};
use super::source::TaskSource;
use crate::locale::Locale;
use crate::ui::day::to_civil;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

#[derive(Clone)]
pub(in crate::ui) enum TaskDetailsEvent {
    Edit(TaskAction),
    Close,
    OpenSource,
    Select(TaskId),
    EditSubtask(TaskId, TaskAction),
    FoldBlock(BlockFold, bool),
    /// The repeat menu asked for the full editor.
    EditRepeat,
    /// One change inside the hand-written repeat editor.
    RepeatEditor(RepeatEditorAction),
}

/// A change the repeat editor asks for. The host owns the draft and the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum RepeatEditorAction {
    Count(u32),
    Unit(RepeatUnit),
    Cadence(Cadence),
    Save,
    Clear,
    Close,
}

/// The day a draft's next occurrence lands on, from the task's own stamp.
///
/// This mirrors the library's arithmetic for the four calendar units, which is all the preview
/// needs: it answers "where does this put the task", not "what will the write store". A draft in
/// hours is left to the library, because hours cross a day boundary and a DST shift.
fn next_occurrence(
    task: &Task,
    draft: crate::ui::editor::RepeatDraft,
    _today: NaiveDate,
) -> Option<NaiveDate> {
    let from = task
        .date(logseq_graph::domain::PlanningKind::Scheduled)
        .or_else(|| task.date(logseq_graph::domain::PlanningKind::Deadline))?;
    let step = i64::from(draft.count.max(1));
    match draft.unit {
        RepeatUnit::Hour => None,
        RepeatUnit::Day => from.checked_add_days(Days::new(step as u64)),
        RepeatUnit::Week => from.checked_add_days(Days::new((step * 7) as u64)),
        RepeatUnit::Month => {
            from.checked_add_months(chrono::Months::new(u32::try_from(step).ok()?))
        }
        RepeatUnit::Year => {
            from.checked_add_months(chrono::Months::new(u32::try_from(step * 12).ok()?))
        }
    }
}

/// The full-width task zoom. The caller owns the draft, planning inputs and resolved outline.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskDetails {
    pub task: Task,
    /// The page or journal label for the source breadcrumb.
    pub page: String,
    pub view: String,
    pub outline: Vec<OutlineRow>,
    pub progress: Option<(usize, usize)>,
    pub input: Entity<TextareaState>,
    /// SCHEDULED, then DEADLINE.
    pub dates: [Entity<DatePickerState>; 2],
    /// The hand-written repetition being edited, when the reader opened that editor.
    pub repeat: Option<crate::ui::editor::RepeatDraft>,
    pub locale: Locale,
    pub today: NaiveDate,
    pub busy: bool,
    pub error: Option<String>,
    pub palette: Palette,
    pub on_event: EventHandler<TaskDetailsEvent>,
}

impl RenderOnce for TaskDetails {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let input = self.input.read(cx);
        let focus = input.focus_handle(cx);
        let draft = (!focus.is_focused(window)).then(|| input.value());
        let preview = draft.as_deref().and_then(directive_preview);
        let source = TaskSource {
            view: self.view.clone(),
            page: self.page.clone(),
            ancestors: self.task.ancestors().to_vec(),
            locale: self.locale,
            palette: p,
            on_open: self.on_event.map(|()| TaskDetailsEvent::OpenSource),
        };
        // Fixed header: top bar plus the centered title/chips column. It never scrolls.
        let header = div()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(p.line))
            .debug_selector(|| "task-header".into())
            .child(self.header())
            .child(
                div().w_full().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(Tokens::DETAILS_COLUMN_WIDTH)
                        .px_6()
                        .pb_4()
                        .child(div().ml(px(32.)).mb_2().child(source))
                        .child(self.text(preview.map(|(headline, _)| headline), &focus))
                        .child(div().ml(px(32.)).child(self.fields(window, cx)))
                        .when_some(self.error.clone(), |el, error| {
                            el.child(
                                div()
                                    .ml(px(32.))
                                    .mt_1()
                                    .text_xs()
                                    .text_color(rgb(p.red))
                                    .child(error),
                            )
                        })
                        .child(
                            div()
                                .ml(px(32.))
                                .mt_1()
                                .text_xs()
                                .text_color(rgb(p.faint))
                                .child(if self.busy {
                                    self.locale.text("saving")
                                } else {
                                    self.locale.text("save-hint")
                                }),
                        )
                        .when_some(self.repeat, |el, draft| {
                            el.child(div().ml(px(32.)).child(self.repeat_editor(draft)))
                        }),
                ),
            );
        // The only scrolling content: the outline, in the same centered 768px column.
        let outline = div()
            .id(gpui::SharedString::from(format!(
                "task-zoom-{}",
                self.task.id()
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .items_start()
            .justify_center()
            .when(!self.task.fold().collapsed() || preview.is_some(), |el| {
                el.child(
                    div()
                        .w_full()
                        .max_w(Tokens::DETAILS_COLUMN_WIDTH)
                        .px_6()
                        .pb_10()
                        .when_some(preview, |el, (_, body)| {
                            el.child(
                                div()
                                    .ml(px(32.))
                                    .mt_3()
                                    .debug_selector(|| "zoom-own-preview".into())
                                    .child(BlockText {
                                        name: "zoom-own-preview".into(),
                                        text: body.to_owned(),
                                        clamp_prose: false,
                                        locale: self.locale,
                                        palette: p,
                                    }),
                            )
                        })
                        .when(!self.task.fold().collapsed(), |el| {
                            el.child(div().ml(px(32.)).mt_3().child(TaskOutline {
                                locale: self.locale,
                                rows: std::mem::take(&mut self.outline),
                                busy: self.busy,
                                palette: p,
                                on_select: self.on_event.map(TaskDetailsEvent::Select),
                                on_change:
                                    self.on_event.map(|(id, action)| {
                                        TaskDetailsEvent::EditSubtask(id, action)
                                    }),
                                on_fold: self.on_event.map(|(block, collapsed)| {
                                    TaskDetailsEvent::FoldBlock(block, collapsed)
                                }),
                            }))
                        }),
                )
            });
        div()
            .id("task-details")
            .debug_selector(|| "task-zoom".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .child(header)
            .child(outline)
    }
}

fn directive_preview(draft: &str) -> Option<(&str, &str)> {
    let mut sections = content_sections(draft);
    match sections.next()? {
        ContentSection::Directive(_) => Some(("", draft)),
        ContentSection::Text(_) if sections.any(|s| matches!(s, ContentSection::Directive(_))) => {
            draft.split_once('\n')
        }
        ContentSection::Text(_) => None,
    }
}

impl TaskDetails {
    fn header(&self) -> Div {
        let lang = self.locale;
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(52.))
            .px_5()
            .flex_shrink_0()
            .child(
                Button::new("close-details")
                    .small()
                    .ghost()
                    .icon(Icon::empty().path("icons/chevron-left.svg"))
                    .label(self.view.clone())
                    .accessibility_label(lang.text("back-to-list"))
                    .tooltip(lang.text("back-to-list"))
                    .on_click(self.on_event.listener(TaskDetailsEvent::Close)),
            )
            // The source breadcrumb and the `o` shortcut are the ways back to Logseq; the header
            // keeps only the way out, so the top bar stays quiet.
            .child(div())
    }

    fn text(&self, title: Option<&str>, focus: &FocusHandle) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let fold = self.task.fold().clone();
        div()
            .relative()
            .when(!self.task.outline().is_empty(), |el| {
                el.child(div().absolute().left(px(-24.)).top_0().child(FoldToggle {
                    id: "toggle-root-outline",
                    expanded: !fold.collapsed(),
                    enabled: !self.busy,
                    compact: false,
                    locale: lang,
                    on_change: self.on_event.map(move |expanded: bool| {
                        TaskDetailsEvent::FoldBlock(fold.clone(), !expanded)
                    }),
                }))
            })
            .flex()
            .items_start()
            .gap(Tokens::SPACE_12)
            .child(StatusCircle {
                status: self.task.status,
                priority: self.task.priority(),
                before: None,
                enabled: !self.busy,
                palette: p,
                on_change: self.on_event.map(TaskDetailsEvent::Edit),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(title, |el, title| {
                        let input = self.input.clone();
                        let title_end = title.len();
                        el.child(
                            div()
                                .id("zoom-title-preview")
                                .debug_selector(|| "zoom-title-preview".into())
                                .track_focus(focus)
                                .tab_index(0)
                                .cursor_text()
                                .min_h(px(32.))
                                .text_size(Tokens::TEXT_ZOOM_TITLE)
                                .line_height(px(32.))
                                .font_weight(FontWeight::BOLD)
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    input.update(cx, |input, cx| {
                                        if title_end == 0 && !input.value().starts_with('\n') {
                                            input.replace_text_in_range(
                                                Some(0..0),
                                                "\n",
                                                window,
                                                cx,
                                            );
                                        }
                                        let end = input.text().offset_to_position(title_end);
                                        input.set_cursor_position(end, window, cx);
                                    });
                                })
                                .child(title.to_owned()),
                        )
                    })
                    .when(title.is_none(), |el| {
                        el.child(
                            div().debug_selector(|| "zoom-title-editor".into()).child(
                                Textarea::new(&self.input)
                                    .appearance(false)
                                    .bordered(false)
                                    .aria_label(lang.text("task-text"))
                                    .px_0()
                                    .py_0()
                                    .text_size(Tokens::TEXT_ZOOM_TITLE)
                                    .line_height(px(32.))
                                    .font_weight(FontWeight::BOLD),
                            ),
                        )
                    }),
            )
    }

    /// One wrapping row of field chips: a muted label and its value.
    fn fields(&self, window: &mut Window, cx: &mut App) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let on_change = self.on_event.map(TaskDetailsEvent::Edit);
        let chip = || {
            div()
                .h(px(26.))
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .px_2()
                .rounded_full()
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.panel))
                .text_size(Tokens::TEXT_BODY_MEDIUM)
        };
        let field = |label: String| {
            div()
                .text_size(Tokens::TEXT_BODY)
                .text_color(rgb(p.muted))
                .child(label)
        };
        let priority_label = match self.task.priority() {
            Some(priority) => format!("{} {}", lang.text("priority"), priority.as_str()),
            None => format!("{}: {}", lang.text("priority"), lang.text("no-priority")),
        };
        let priority = match self.task.priority() {
            Some(priority) => Button::new("detail-priority")
                .small()
                .ghost()
                .child(priority_flag(priority, p)),
            None => Button::new("detail-priority")
                .small()
                .ghost()
                .child(priority_ghost(p)),
        }
        .accessibility_label(priority_label)
        .disabled(self.busy);
        div()
            .mt_3()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .debug_selector(|| "task-fields".into())
            .child(
                chip().child(field(lang.text("status"))).child(status_menu(
                    self.task.status,
                    Button::new("detail-status")
                        .small()
                        .ghost()
                        .label(format!("{}  ▾", self.task.status.as_str()))
                        .disabled(self.busy),
                    &on_change,
                )),
            )
            .child(
                chip()
                    .child(field(lang.text("priority")))
                    .child(priority_menu(
                        self.task.priority(),
                        priority,
                        usize::MAX,
                        lang,
                        &on_change,
                        window,
                        cx,
                    )),
            )
            .child(
                chip()
                    .child(field(lang.text("scheduled-short")))
                    .child(self.date_field(&self.dates[0])),
            )
            .child(
                chip()
                    .child(field(lang.text("deadline-short")))
                    .child(self.date_field(&self.dates[1])),
            )
            .child(
                chip()
                    .child(field(lang.text("repeat")))
                    .child(self.repeat_field(lang, p, window, cx)),
            )
            .when_some(self.progress, |el, (completed, total)| {
                el.child(
                    chip().child(field(lang.text("progress"))).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(64.))
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(rgb(p.line))
                                    .child(
                                        div()
                                            .w(relative(completed as f32 / total as f32))
                                            .h_full()
                                            .rounded_full()
                                            .bg(rgb(p.muted)),
                                    ),
                            )
                            .child(format!("{completed}/{total}")),
                    ),
                )
            })
    }

    /// The hand-written repeat editor: a count, a unit, and what a completion does.
    ///
    /// The three cadences differ in behaviour a symbol cannot convey, so each carries a sentence.
    /// The preview names the rule it will write and the day it lands on, because the whole point of
    /// offering a form is that the reader does not have to know the grammar.
    fn repeat_editor(&self, draft: crate::ui::editor::RepeatDraft) -> gpui::Stateful<Div> {
        let (lang, p, today) = (self.locale, self.palette, self.today);
        let on_event = self.on_event.clone();
        let emit = |action: RepeatEditorAction| {
            let on_event = on_event.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_event.emit(TaskDetailsEvent::RepeatEditor(action), window, cx);
            }
        };
        let units = RepeatUnit::ALL.map(|unit| {
            let chosen = unit == draft.unit;
            div()
                .id(gpui::SharedString::from(format!(
                    "repeat-unit-{}",
                    unit.as_str()
                )))
                .debug_selector(move || format!("repeat-unit-{}", unit.as_str()))
                .h(px(28.))
                .px_3()
                .flex()
                .items_center()
                .rounded(Tokens::RADIUS_MD)
                .border_1()
                .border_color(rgb(if chosen { p.blue } else { p.line }))
                .when(chosen, |el| el.bg(rgb(p.blue_tint)))
                .text_size(Tokens::TEXT_BODY)
                .text_color(rgb(if chosen { p.blue_ink } else { p.muted }))
                .cursor_pointer()
                .hover(|el| el.bg(rgb(p.hover)))
                .on_click(emit(RepeatEditorAction::Unit(unit)))
                .child(lang.repeat_unit(unit))
        });
        let cadences = Cadence::ALL.map(|cadence| {
            let chosen = cadence == draft.cadence;
            div()
                .id(gpui::SharedString::from(format!(
                    "repeat-cadence-{}",
                    cadence.as_str()
                )))
                .debug_selector(move || format!("repeat-cadence-{}", cadence.as_str()))
                .flex_1()
                .p_2()
                .rounded(Tokens::RADIUS_MD)
                .border_1()
                .border_color(rgb(if chosen { p.blue } else { p.line }))
                .when(chosen, |el| el.bg(rgb(p.blue_tint)))
                .cursor_pointer()
                .hover(|el| el.bg(rgb(p.hover)))
                .on_click(emit(RepeatEditorAction::Cadence(cadence)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Tokens::SPACE_6)
                        .child(
                            div()
                                .text_size(Tokens::TEXT_XSMALL)
                                .text_color(rgb(if chosen { p.blue } else { p.faint }))
                                .child(cadence.as_str()),
                        )
                        .child(
                            div()
                                .text_size(Tokens::TEXT_BODY)
                                .text_color(rgb(p.ink))
                                .child(lang.repeat_cadence(cadence)),
                        ),
                )
                .child(
                    div()
                        .mt_1()
                        .text_size(Tokens::TEXT_XSMALL)
                        .line_height(px(15.))
                        .text_color(rgb(p.faint))
                        .child(lang.repeat_cadence_hint(cadence)),
                )
        });
        let next = next_occurrence(&self.task, draft, today);
        div()
            .id("repeat-editor")
            .debug_selector(|| "repeat-editor".into())
            .mt_3()
            .p_3()
            .rounded(Tokens::RADIUS_LG)
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.panel))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(Tokens::TEXT_XSMALL)
                    .text_color(rgb(p.muted))
                    .child(lang.text("repeat-every")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .rounded(Tokens::RADIUS_MD)
                            .border_1()
                            .border_color(rgb(p.line))
                            .bg(rgb(p.canvas))
                            .child(
                                Button::new("repeat-dec")
                                    .ghost()
                                    .small()
                                    .label("−")
                                    .disabled(self.busy || draft.count <= 1)
                                    .on_click(emit(RepeatEditorAction::Count(
                                        draft.count.saturating_sub(1).max(1),
                                    ))),
                            )
                            .child(
                                div()
                                    .w(px(34.))
                                    .text_center()
                                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                                    .child(draft.count.to_string()),
                            )
                            .child(
                                Button::new("repeat-inc")
                                    .ghost()
                                    .small()
                                    .label("+")
                                    .disabled(self.busy)
                                    .on_click(emit(RepeatEditorAction::Count(draft.count + 1))),
                            ),
                    )
                    .children(units),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(Tokens::TEXT_XSMALL)
                    .text_color(rgb(p.muted))
                    .child(lang.text("repeat-cadence")),
            )
            .child(div().flex().gap_2().children(cadences))
            .child(
                div()
                    .mt_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(Tokens::TEXT_XSMALL)
                    .text_color(rgb(p.muted))
                    .child(
                        div()
                            .font_family("monospace")
                            .text_color(rgb(p.ink))
                            .child(draft.repeat().spelling()),
                    )
                    .child(div().child(lang.repeat_rhythm(draft.repeat())))
                    .when_some(next, |el, next| {
                        el.child(div().ml_auto().child(lang.variable(
                            "repeat-preview",
                            "date",
                            lang.task_date(next, today),
                        )))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("repeat-clear-repeat")
                            .ghost()
                            .small()
                            .label(lang.text("repeat-remove"))
                            .disabled(self.busy)
                            .on_click(emit(RepeatEditorAction::Clear)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("repeat-cancel")
                            .ghost()
                            .small()
                            .label(lang.text("cancel"))
                            .on_click(emit(RepeatEditorAction::Close)),
                    )
                    .child(
                        Button::new("repeat-save")
                            .primary()
                            .small()
                            .label(lang.text("save"))
                            .disabled(self.busy)
                            .on_click(emit(RepeatEditorAction::Save)),
                    ),
            )
    }

    /// The repeat chip: the task's rhythm, said in words, opening the picker.
    ///
    /// A task with no repetition offers the same chip with "None" in it, so the control is always
    /// in the same place — a reader who has never set one can still find where to.
    fn repeat_field(&self, lang: Locale, p: Palette, window: &mut Window, cx: &mut App) -> Div {
        let (kind, repeat) = super::repeat_target(&self.task);
        // Without a stamp there is nowhere to put a repetition, so the control explains that
        // instead of opening a menu whose every choice would fail.
        if repeat.is_none() && self.task.planned(kind).is_none() {
            return div()
                .text_size(Tokens::TEXT_BODY)
                .text_color(rgb(p.faint))
                .child(lang.text("repeat-needs-date"));
        }
        let label = repeat.map_or_else(
            || lang.text("no-repeat"),
            |repeat| lang.repeat_rhythm(repeat),
        );
        let trigger = Button::new("detail-repeat")
            .small()
            .ghost()
            .accessibility_label(format!("{} {label}", lang.text("repeat")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Tokens::SPACE_4)
                    .text_color(rgb(if repeat.is_some() { p.ink } else { p.faint }))
                    .child(label)
                    .child(div().text_color(rgb(p.faint)).child("▾")),
            )
            .disabled(self.busy);
        // The menu asks for the editor with its own event; the details pane forwards it to the
        // host, which owns the draft.
        let on_pick = self.on_event.map(TaskDetailsEvent::Edit);
        let on_custom = self.on_event.map(|event: RepeatPickerEvent| match event {
            RepeatPickerEvent::Custom => TaskDetailsEvent::EditRepeat,
        });
        div()
            .debug_selector(|| "repeat-field".into())
            .min_w_0()
            .child(repeat_menu(
                RepeatMenu {
                    current: repeat,
                    kind,
                    key: usize::MAX,
                    locale: lang,
                    on_pick,
                    on_custom,
                },
                trigger,
                window,
                cx,
            ))
    }

    fn date_field(&self, state: &Entity<DatePickerState>) -> Div {
        let (lang, today) = (self.locale, self.today);
        let next_week = today + Days::new(7 - u64::from(today.weekday().num_days_from_monday()));
        let presets = [
            (lang.text("today"), today),
            (lang.text("tomorrow"), today + Days::new(1)),
            (lang.text("next-week"), next_week),
        ];
        div().min_w_0().child(
            DatePicker::new(state)
                .small()
                .appearance(false)
                .w(px(120.))
                .placeholder(lang.text("no-date"))
                .cleanable(true)
                .disabled(self.busy)
                .presets(
                    presets
                        .into_iter()
                        .map(|(label, day)| DateRangePreset::single(label, to_civil(day)))
                        .collect(),
                ),
        )
    }
}
