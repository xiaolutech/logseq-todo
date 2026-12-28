use chrono::{Days, NaiveDate};
use gpui::{
    App, Div, ElementId, Entity, EntityInputHandler, FocusHandle, Focusable, FontWeight,
    IntoElement, MouseButton, RenderOnce, Window, div, prelude::*, px, rgb,
};
use gpui_component::{
    Disableable, Icon, Sizable, Size,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    input::{RopeExt, Textarea, TextareaState},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_graph::document::{ContentSection, content_sections};
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::{BlockFold, Cadence, DateKind, RepeatUnit, Task, TaskId};

use super::block_text::BlockText;
use super::fold::FoldToggle;
use super::marker::StatusPill;
use super::menu::{RepeatMenu, RepeatPickerEvent, priority_menu, repeat_menu, status_menu};
use super::meta::{TaskDate, TaskProgress, TaskRepeat};
use super::outline::{BlockTarget, OutlineDraft, OutlineRow, TaskOutline};
use super::planning::{DateAnchor, PlanningMenu};
use super::priority::{priority_flag, priority_ghost};
use super::source::{Crumb, TaskSource};
use super::title::rich_text;
use super::{PickerKey, TaskAction};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;
use crate::ui::workflow::StatusOptions;

#[derive(Clone)]
pub(in crate::ui) enum TaskDetailsEvent {
    Edit(TaskAction),
    Close,
    Select(TaskId),
    EditBlock(TaskId, BlockTarget),
    Reveal(MetaField),
    SetDate(PlanningKind, Option<NaiveDate>),
    EditSubtask(TaskId, TaskAction),
    FoldBlock(BlockFold, bool),
    /// The repeat menu asked for the full editor.
    EditRepeat,
    /// One change inside the hand-written repeat editor.
    RepeatEditor(RepeatEditorAction),
    /// Show this task as the full-page Zoom instead of the pane beside the list.
    OpenFullPage,
    /// Return this task to the side pane on a wide window.
    OpenInPane,
}

/// A field of the metadata line, shown once it is set or the reader asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum MetaField {
    Priority,
    Planned,
    Due,
    Repeat,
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

/// The task Zoom, a whole page or a pane beside the list. The caller owns the drafts, planning
/// inputs and resolved outline.
#[derive(IntoElement)]
pub(in crate::ui) struct TaskDetails {
    pub task: Task,
    pub status_options: StatusOptions,
    /// The page or journal label that starts the breadcrumb.
    pub page: String,
    pub view: String,
    pub trail: Vec<Crumb>,
    /// Shown beside the list, which stays the way back, so the header offers only a close.
    pub pane: bool,
    /// Wide enough that the full-page Zoom can return to the side pane.
    pub pane_available: bool,
    pub outline: Vec<OutlineRow>,
    pub draft: Option<OutlineDraft>,
    pub revealed: Vec<MetaField>,
    pub progress: Option<(usize, usize)>,
    pub input: Entity<TextareaState>,
    pub due_soon_days: i64,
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
        let preview = draft.as_deref().map(title_preview);
        // A plain title's preview has no body; only a block with lines under its headline
        // renders the own-block preview.
        let preview_body = preview
            .map(|(_, body)| body)
            .filter(|body| !body.is_empty());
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
                        .pt_1()
                        .pb_4()
                        .child(self.text(
                            preview.map(|(headline, _)| headline),
                            &focus,
                            self.meta(window, cx),
                            window,
                            cx,
                        ))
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
                        .when_some(self.repeat, |el, draft| {
                            el.child(div().ml(px(32.)).min_w_0().child(self.repeat_editor(draft)))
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
            .when(
                !self.task.fold().collapsed() || preview_body.is_some(),
                |el| {
                    el.child(
                        div()
                            .w_full()
                            .max_w(Tokens::DETAILS_COLUMN_WIDTH)
                            .px_6()
                            .pb_10()
                            .when_some(preview_body, |el, body| {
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
                                el.child(div().mt_3().child(TaskOutline {
                                    locale: self.locale,
                                    rows: std::mem::take(&mut self.outline),
                                    root: self.task.id().clone(),
                                    draft: self.draft.take(),
                                    busy: self.busy,
                                    workflow: self.status_options.workflow,
                                    today: self.today,
                                    palette: p,
                                    on_select: self.on_event.map(TaskDetailsEvent::Select),
                                    on_change: self.on_event.map(|(id, action)| {
                                        TaskDetailsEvent::EditSubtask(id, action)
                                    }),
                                    on_fold: self.on_event.map(|(block, collapsed)| {
                                        TaskDetailsEvent::FoldBlock(block, collapsed)
                                    }),
                                    on_edit: self.on_event.map(|(owner, target)| {
                                        TaskDetailsEvent::EditBlock(owner, target)
                                    }),
                                }))
                            }),
                    )
                },
            );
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

/// The read-only headline and the body below it.
///
/// A block that opens with a directive has no headline, so the whole block is body; any other
/// block shows its first line as the title, rendered inline, and the remaining lines as body.
fn title_preview(draft: &str) -> (&str, &str) {
    match content_sections(draft).next() {
        Some(ContentSection::Directive(_)) => ("", draft),
        _ => draft.split_once('\n').unwrap_or((draft, "")),
    }
}

impl TaskDetails {
    /// The way out and the outline path: `← Page › … › parent`, or the path and a close in a pane.
    fn header(&self) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let back = format!("{} {}", lang.text("back-to-list"), self.view);
        // One close control, used on the left of a full-page trail or on the right of a pane.
        let (close_icon, close_label) = if self.pane {
            ("icons/close.svg", lang.text("back-to-list"))
        } else {
            ("icons/arrow-left.svg", back)
        };
        let close = Button::new("close-details")
            .debug_selector(|| "close-details".into())
            .small()
            .ghost()
            .icon(Icon::empty().path(close_icon))
            .accessibility_label(close_label.clone())
            .tooltip(close_label)
            .on_click(self.on_event.listener(TaskDetailsEvent::Close));
        let source = div().flex_1().min_w_0().child(TaskSource {
            page: self.page.clone(),
            trail: self.trail.clone(),
            locale: lang,
            palette: p,
            on_select: self.on_event.map(TaskDetailsEvent::Select),
        });
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(52.))
            .px_5()
            .flex_shrink_0();
        if self.pane {
            let full_page = lang.text("open-full-page");
            row = row
                .child(source)
                .child(
                    Button::new("open-full-page")
                        .debug_selector(|| "open-full-page".into())
                        .small()
                        .ghost()
                        .icon(Icon::empty().path("icons/maximize-2.svg"))
                        .accessibility_label(full_page.clone())
                        .tooltip(full_page)
                        .on_click(self.on_event.listener(TaskDetailsEvent::OpenFullPage)),
                )
                .child(close);
        } else {
            row = row.child(close).child(source);
            if self.pane_available {
                let in_pane = lang.text("open-in-pane");
                row = row.child(
                    Button::new("open-in-pane")
                        .debug_selector(|| "open-in-pane".into())
                        .small()
                        .ghost()
                        .icon(Icon::empty().path("icons/panel-right.svg"))
                        .accessibility_label(in_pane.clone())
                        .tooltip(in_pane)
                        .on_click(self.on_event.listener(TaskDetailsEvent::OpenInPane)),
                );
            }
        }
        row
    }

    fn status_control(&self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let lang = self.locale;
        status_menu(
            self.task.status,
            Button::new("detail-status")
                .xsmall()
                .custom(ButtonCustomVariant::new(cx))
                .w(StatusPill::width(window))
                .h(px(17.))
                .px_0()
                .accessibility_label(format!(
                    "{} {}",
                    lang.text("status"),
                    self.task.status.as_str()
                ))
                .child(StatusPill {
                    status: self.task.status,
                    before: None,
                    next: None,
                    palette: self.palette,
                    on_change: self.on_event.map(TaskDetailsEvent::Edit),
                })
                .disabled(self.busy),
            usize::MAX,
            self.status_options,
            self.palette,
            &self.on_event.map(TaskDetailsEvent::Edit),
            None,
            None,
            MouseButton::Left,
            window,
            cx,
        )
    }

    fn text(
        &self,
        title: Option<&str>,
        focus: &FocusHandle,
        meta: Div,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let lang = self.locale;
        // The status pill and, under it on the field line, the progress share one centered column.
        let slot = super::marker::StatusPill::width(window) + px(4.);
        let progress = self.progress.filter(|(_, total)| *total > 0);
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
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Tokens::SPACE_12)
                    .child(
                        div()
                            .w(slot)
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .mt(px(8.))
                            .child(self.status_control(window, cx)),
                    )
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
                                                if title_end == 0
                                                    && !input.value().starts_with('\n')
                                                {
                                                    input.replace_text_in_range(
                                                        Some(0..0),
                                                        "\n",
                                                        window,
                                                        cx,
                                                    );
                                                }
                                                let end =
                                                    input.text().offset_to_position(title_end);
                                                input.set_cursor_position(end, window, cx);
                                            });
                                        })
                                        .child(rich_text(
                                            ElementId::named_usize("zoom-title-preview-text", 0),
                                            title.to_owned(),
                                            self.palette,
                                        )),
                                )
                            })
                            .when(title.is_none(), |el| {
                                el.child(
                                    div().debug_selector(|| "zoom-title-editor".into()).child(
                                        Textarea::new(&self.input)
                                            .with_size(Size::XSmall)
                                            .appearance(false)
                                            .bordered(false)
                                            .aria_label(lang.text("task-text"))
                                            .px_0()
                                            .py_0()
                                            .ml(px(-4.))
                                            .text_size(Tokens::TEXT_ZOOM_TITLE)
                                            .line_height(px(32.))
                                            .font_weight(FontWeight::BOLD),
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Tokens::SPACE_12)
                    .child(
                        div()
                            .w(slot)
                            .flex_shrink_0()
                            .mt_1()
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(progress, |el, (done, total)| {
                                el.child(TaskProgress {
                                    done,
                                    total,
                                    palette: self.palette,
                                })
                            }),
                    )
                    .child(div().flex_1().min_w_0().child(meta)),
            )
    }

    /// The fields that are set, drawn with the list row's own pieces so a task reads the same in
    /// both places; each piece opens its editor, and a menu shows an empty field.
    fn meta(&self, window: &mut Window, cx: &mut App) -> Div {
        let (lang, p) = (self.locale, self.palette);
        let on_change = self.on_event.map(TaskDetailsEvent::Edit);
        let (kind, repeat) = super::repeat_target(&self.task);
        let set = [
            (MetaField::Priority, self.task.priority().is_some()),
            (
                MetaField::Planned,
                self.task.date(PlanningKind::Scheduled).is_some(),
            ),
            (
                MetaField::Due,
                self.task.date(PlanningKind::Deadline).is_some(),
            ),
            (MetaField::Repeat, repeat.is_some()),
        ];
        let mut row = div()
            .mt_1()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap_x(px(2.))
            .gap_y(px(2.))
            .ml(px(-5.))
            .text_size(Tokens::TEXT_SMALL)
            .line_height(px(16.))
            .text_color(rgb(p.muted))
            .debug_selector(|| "task-fields".into());
        let mut missing = Vec::new();
        for (field, is_set) in set {
            if !is_set && !self.revealed.contains(&field) {
                missing.push(field);
                continue;
            }
            row = row.child(match field {
                MetaField::Priority => {
                    let trigger = field_button("detail-priority")
                        .map(|button| match self.task.priority() {
                            Some(priority) => button.child(priority_flag(priority, p)),
                            None => button.child(priority_ghost(p)),
                        })
                        .accessibility_label(lang.text("priority"))
                        .disabled(self.busy);
                    div()
                        .child(priority_menu(
                            self.task.priority(),
                            trigger,
                            PickerKey::Detail,
                            lang,
                            &on_change,
                            None,
                            None,
                            window,
                            cx,
                        ))
                        .into_any_element()
                }
                MetaField::Planned => self
                    .date_field(PlanningKind::Scheduled, window, cx)
                    .into_any_element(),
                MetaField::Due => self
                    .date_field(PlanningKind::Deadline, window, cx)
                    .into_any_element(),
                MetaField::Repeat => self
                    .repeat_field(kind, repeat, window, cx)
                    .into_any_element(),
            });
        }
        if missing.is_empty() {
            return row;
        }
        let on_event = self.on_event.clone();
        row.child(
            Button::new("add-property")
                .xsmall()
                .ghost()
                .label(lang.text("add-property"))
                .disabled(self.busy)
                .dropdown_menu(move |menu, _, _| {
                    missing.iter().fold(menu, |menu, &field| {
                        let name = match field {
                            MetaField::Priority => "priority",
                            MetaField::Planned => "scheduled-short",
                            MetaField::Due => "deadline-short",
                            MetaField::Repeat => "repeat",
                        };
                        menu.item(
                            PopupMenuItem::new(lang.text(name))
                                .on_click(on_event.listener(TaskDetailsEvent::Reveal(field))),
                        )
                    })
                }),
        )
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
                .min_w_0()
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
            .child(div().flex().min_w_0().gap_2().children(cadences))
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
    fn repeat_field(
        &self,
        kind: logseq_graph::domain::PlanningKind,
        repeat: Option<logseq_todo::tasks::Repeat>,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let (lang, p) = (self.locale, self.palette);
        // Without a stamp there is nowhere to put a repetition, so the control explains that
        // instead of opening a menu whose every choice would fail.
        if repeat.is_none() && self.task.planned(kind).is_none() {
            return div()
                .text_size(Tokens::TEXT_BODY)
                .text_color(rgb(p.faint))
                .child(lang.text("repeat-needs-date"));
        }
        // The list row's repeat, then the cadence it hides, so `++1w` and `.+1w` no longer read
        // the same; a repetition on the deadline says so, since the row's tooltip is out of sight.
        let label = repeat.map_or_else(
            || lang.text("no-repeat"),
            |repeat| {
                format!(
                    "{} · {}",
                    lang.repeat_rhythm(repeat),
                    lang.repeat_cadence(repeat.cadence)
                )
            },
        );
        let token = self.task.repeater(kind).map(str::to_owned);
        let trigger = field_button("detail-repeat")
            .accessibility_label(format!("{} {label}", lang.text("repeat")))
            .child(match repeat {
                Some(repeat) => div()
                    .flex()
                    .items_center()
                    .gap(Tokens::SPACE_4)
                    .child(TaskRepeat {
                        repeat,
                        token,
                        locale: lang,
                        palette: p,
                    })
                    .child(
                        div()
                            .px(px(3.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(p.line))
                            .text_size(px(10.5))
                            .line_height(px(14.))
                            .text_color(rgb(p.blue))
                            .child(repeat.cadence.as_str()),
                    )
                    .when(kind == logseq_graph::domain::PlanningKind::Deadline, |el| {
                        el.child(lang.text("deadline-short"))
                    }),
                None => div()
                    .flex()
                    .items_center()
                    .gap(Tokens::SPACE_4)
                    .text_color(rgb(p.faint))
                    .child(glyph("icons/repeat.svg", 10., p.faint))
                    .child(label),
            })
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

    /// A planning day as the list row draws it; it opens a calendar with the usual shortcuts.
    fn date_field(
        &self,
        kind: PlanningKind,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let (lang, p, today) = (self.locale, self.palette, self.today);
        let (slot, key, icon) = match kind {
            PlanningKind::Scheduled => (0usize, "scheduled-short", "icons/calendar.svg"),
            PlanningKind::Deadline => (1usize, "deadline-short", "icons/flag.svg"),
        };
        let planned = self.task.planned(kind);
        let spoken = match planned {
            Some(planned) => format!("{} {}", lang.text(key), planned.day.format("%Y-%m-%d")),
            None => format!("{} {}", lang.text(key), lang.text("no-date")),
        };
        let trigger = field_button(("detail-date", slot))
            .accessibility_label(spoken)
            .disabled(self.busy)
            .map(|button| match planned {
                Some(planned) => button.child(TaskDate {
                    kind: match kind {
                        PlanningKind::Scheduled => DateKind::Scheduled,
                        PlanningKind::Deadline => DateKind::Deadline,
                    },
                    row: usize::MAX,
                    date: planned.day,
                    time: planned.time,
                    matching_view: None,
                    active: self.task.is_active(),
                    today,
                    due_soon_days: self.due_soon_days,
                    locale: lang,
                    palette: p,
                    preset: None,
                }),
                None => button.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Tokens::SPACE_4)
                        .text_color(rgb(p.faint))
                        .child(glyph(icon, 10., p.faint))
                        .child(format!("{} {}", lang.text(key), lang.text("no-date"))),
                ),
            });
        div()
            .debug_selector(move || format!("date-field-{slot}"))
            .child(
                PlanningMenu {
                    id: ("detail-date-picker", slot).into(),
                    kind,
                    current: planned.map(|stamp| stamp.day),
                    today,
                    locale: lang,
                    palette: p,
                    on_change: self
                        .on_event
                        .map(move |day| TaskDetailsEvent::SetDate(kind, day)),
                    open: None,
                    open_calendar: false,
                    on_open_change: None,
                }
                .attach(trigger, DateAnchor::Tag(px(5.)), window, cx),
            )
    }
}

/// The frame every metadata piece sits in: no chrome until hovered, so the piece itself looks
/// exactly as it does in the list row.
fn field_button(id: impl Into<gpui::ElementId>) -> Button {
    Button::new(id)
        .xsmall()
        .ghost()
        .compact()
        .h(px(20.))
        .px(px(5.))
}
