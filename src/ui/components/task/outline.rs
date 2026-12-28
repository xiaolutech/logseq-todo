use chrono::NaiveDate;
use gpui::{
    AnyElement, App, ElementId, Entity, IntoElement, RenderOnce, SharedString, Window, div,
    prelude::*, px, rgb,
};
use gpui_component::input::{Textarea, TextareaState};
use gpui_component::{Sizable, Size};
use logseq_todo::tasks::{BlockFold, Task, TaskId};

use super::PickerKey;
use super::TaskAction;
use super::actions::{RowActions, RowActionsReveal};
use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront};
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::open::OpenTask;
use super::title::{rich_text, style_terminal_title};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::workflow::Workflow;

/// One source-ordered block, resolved by the composition boundary, not by the view.
pub(in crate::ui) struct OutlineRow {
    pub text: String,
    pub level: u32,
    pub task: Option<Task>,
    pub fold: BlockFold,
    pub expanded: Option<bool>,
    /// The task whose outline holds this block, and the block's index in it.
    pub owner: TaskId,
    pub entry: usize,
}

/// Where the outline's one open editor writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ui) enum BlockTarget {
    /// The block at this index of the owner's outline.
    Entry(usize),
    /// A new block after the one at this index, and after its children.
    After(usize),
    /// A new last child of the owner.
    Append,
}

/// The block being edited in place.
#[derive(Clone)]
pub(in crate::ui) struct OutlineDraft {
    pub owner: TaskId,
    pub target: BlockTarget,
    /// The level a new block is drawn at.
    pub level: u32,
    pub input: Entity<TextareaState>,
}

/// The key context the Zoom outline's block editor sits in, for the outliner's own keys.
pub(in crate::ui) const OUTLINE_BLOCK_CONTEXT: &str = "OutlineBlock";

fn draft_editor(input: &Entity<TextareaState>) -> AnyElement {
    // The textarea pads its editor by the size's input_py, independently of the outer
    // `.px_0().py_0()`. Medium would push the text 8px below the row top, leaving the bullet
    // hanging above the first line; XSmall has no vertical inset. Its 4px horizontal inset is
    // pulled back so the caret and text keep the static row's left edge.
    div()
        .debug_selector(|| "outline-editor".into())
        .key_context(OUTLINE_BLOCK_CONTEXT)
        .ml(px(-4.))
        .child(
            Textarea::new(input)
                .with_size(Size::XSmall)
                .appearance(false)
                .bordered(false)
                .px_0()
                .py_0()
                .text_size(Tokens::TEXT_DETAIL_SMALL)
                .line_height(px(22.)),
        )
        .into_any_element()
}

fn note_dot(p: Palette) -> AnyElement {
    // Centre the 5px dot in the 22px line box, matching the body's first line.
    div()
        .debug_selector(|| "outline-note-dot".into())
        .size(px(5.))
        .mt(px(8.5))
        .rounded_full()
        .bg(rgb(p.faint))
        .into_any_element()
}

/// The zoom page's outline. It is the list's bullet with the page's own markers, so a nested block
/// here steps in and reveals its controls exactly like a row in the list does.
#[derive(IntoElement)]
pub(super) struct TaskOutline {
    pub rows: Vec<OutlineRow>,
    /// The zoomed task, which a new last block is appended to.
    pub root: TaskId,
    pub draft: Option<OutlineDraft>,
    pub busy: bool,
    pub workflow: Workflow,
    pub today: NaiveDate,
    pub locale: Locale,
    pub palette: Palette,
    pub on_select: EventHandler<TaskId>,
    pub on_change: EventHandler<(TaskId, TaskAction)>,
    pub on_fold: EventHandler<(BlockFold, bool)>,
    pub on_edit: EventHandler<(TaskId, BlockTarget)>,
}

impl RenderOnce for TaskOutline {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            rows,
            root,
            draft,
            busy,
            workflow,
            today,
            locale,
            palette: p,
            on_select,
            on_change,
            on_fold,
            on_edit,
        } = self;
        let new_row = |draft: &OutlineDraft| Bullet {
            id: "outline-new-block".into(),
            debug: "outline-new-block".to_owned(),
            depth: draft.level.saturating_sub(1).min(3) as usize,
            group: "outline-new-block".into(),
            padding: 5.,
            selected: false,
            palette: p,
            front: BulletFront {
                group: "outline-new-block".into(),
                open: None,
                fold: None,
            },
            marker: note_dot(p),
            body: draft_editor(&draft.input),
            on_click: None,
        };
        // A new block goes after its anchor's children, which are the rows drawn deeper than it.
        let mut insert_at = match draft.as_ref().map(|draft| &draft.target) {
            Some(BlockTarget::Append) => Some(rows.len()),
            Some(BlockTarget::After(anchor)) => {
                let draft = draft.as_ref().expect("a target has a draft");
                rows.iter()
                    .position(|row| row.owner == draft.owner && row.entry == *anchor)
                    .map(|start| {
                        rows[start + 1..]
                            .iter()
                            .position(|row| row.level <= rows[start].level)
                            .map_or(rows.len(), |end| start + 1 + end)
                    })
            }
            _ => None,
        };
        let editing = draft.as_ref().and_then(|draft| match draft.target {
            BlockTarget::Entry(entry) => Some((draft.owner.clone(), entry, draft.input.clone())),
            _ => None,
        });
        let mut children = Vec::with_capacity(rows.len() + 2);
        let count = rows.len();
        let on_add = on_edit.clone();
        let mut render_row = move |index: usize, row: OutlineRow| {
            let depth = row.level.saturating_sub(1).min(3) as usize;
            let group: SharedString = format!("outline-{index}").into();
            let fold = row.fold.clone();
            let open = row.task.as_ref().map(|task| {
                let id = task.id().clone();
                OpenTask {
                    locale,
                    palette: p,
                    dots: true,
                    on_open: on_select.map(move |()| id.clone()),
                }
                .into_any_element()
            });
            let chevron = row.expanded.map(|expanded| {
                FoldToggle {
                    id: "toggle-outline",
                    expanded,
                    enabled: !busy,
                    compact: true,
                    locale,
                    on_change: on_fold.map(move |expanded: bool| (fold.clone(), !expanded)),
                }
                .into_any_element()
            });
            let edit = on_edit.map({
                let owner = row.owner.clone();
                let entry = row.entry;
                move |()| (owner.clone(), BlockTarget::Entry(entry))
            });
            let input = editing
                .as_ref()
                .filter(|(owner, entry, _)| *owner == row.owner && *entry == row.entry)
                .map(|(_, _, input)| input.clone());
            let (marker, body): (AnyElement, AnyElement) = match row.task.as_ref() {
                Some(task) => {
                    let id = task.id().clone();
                    let change = on_change.map(move |action| (id.clone(), action));
                    let hover_state = window.use_keyed_state(
                        ElementId::named_usize("outline-row-hover", index),
                        cx,
                        |_, _| false,
                    );
                    let hovered = *hover_state.read(cx);
                    let hover_for_body = hover_state.clone();
                    let marker = StatusCircle {
                        status: task.status,
                        priority: task.priority(),
                        before: None,
                        enabled: !busy,
                        palette: p,
                        on_change: change.clone(),
                    }
                    .into_any_element();
                    let title = match &input {
                        Some(input) => draft_editor(input),
                        None => div()
                            .text_size(Tokens::TEXT_DETAIL_SMALL)
                            .line_height(px(22.))
                            .map(|el| style_terminal_title(el, task.status, p))
                            .child(rich_text(
                                ElementId::named_usize("outline-task-text", index),
                                task.title.clone(),
                                p,
                            ))
                            .when(!task.directives().is_empty(), |el| {
                                el.child(BlockText {
                                    name: format!("outline-task-directives-{index}").into(),
                                    text: task.directives().to_owned(),
                                    clamp_prose: false,
                                    locale,
                                    palette: p,
                                })
                            })
                            .into_any_element(),
                    };
                    let body = div()
                        .id(ElementId::named_usize("outline-row-body", index))
                        .on_hover(move |is_hovered, _window, cx| {
                            hover_for_body.update(cx, |state, cx| {
                                if *state != *is_hovered {
                                    *state = *is_hovered;
                                    cx.notify();
                                }
                            });
                        })
                        .relative()
                        .flex()
                        .items_start()
                        .gap(Tokens::SPACE_8)
                        .child(div().mt(Tokens::SPACE_4).flex_shrink_0().child(StatusPill {
                            status: task.status,
                            before: None,
                            next: workflow.toggle(task.status).filter(|_| !busy),
                            palette: p,
                            on_change: change.clone(),
                        }))
                        .child(
                            div()
                                .debug_selector(move || format!("outline-task-title-slot-{index}"))
                                .flex_1()
                                .min_w_0()
                                .child(title),
                        )
                        .when(input.is_none() && !busy, |el| {
                            el.child(RowActions {
                                key: PickerKey::Outline(index),
                                group: group.clone(),
                                debug_prefix: "outline-",
                                reveal: RowActionsReveal::Overlay,
                                task: task.clone(),
                                selected: false,
                                editable: !busy,
                                today,
                                locale,
                                palette: p,
                                picker: None,
                                on_picker: None,
                                on_change: change,
                                on_edit: None,
                                hovered,
                                on_shield_click: Some(edit.clone()),
                            })
                        })
                        .into_any_element();
                    (marker, body)
                }
                None => {
                    let body = match &input {
                        Some(input) => draft_editor(input),
                        None => div()
                            .text_size(Tokens::TEXT_DETAIL_SMALL)
                            .line_height(px(22.))
                            .child(BlockText {
                                name: format!("outline-text-{index}").into(),
                                text: row.text,
                                clamp_prose: false,
                                locale,
                                palette: p,
                            })
                            .into_any_element(),
                    };
                    (note_dot(p), body)
                }
            };
            let on_click = input.is_none().then_some(edit);
            Bullet {
                id: ElementId::Name(format!("outline-row-{index}").into()),
                debug: format!("outline-row-{index}"),
                depth,
                group: group.clone(),
                padding: 5.,
                selected: false,
                palette: p,
                front: BulletFront {
                    group,
                    open,
                    fold: chevron,
                },
                marker,
                body,
                on_click,
            }
        };
        for (index, row) in rows.into_iter().enumerate() {
            if insert_at == Some(index)
                && let Some(draft) = &draft
            {
                children.push(new_row(draft).into_any_element());
                insert_at = None;
            }
            children.push(render_row(index, row).into_any_element());
        }
        if insert_at == Some(count)
            && let Some(draft) = &draft
        {
            children.push(new_row(draft).into_any_element());
        }
        let appending = matches!(
            draft.as_ref().map(|draft| &draft.target),
            Some(BlockTarget::Append)
        );
        div()
            .debug_selector(|| "task-outline".into())
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_2)
            .children(children)
            .when(!appending, |el| {
                el.child(
                    div()
                        .id("outline-add-block")
                        .debug_selector(|| "outline-add-block".into())
                        .ml(px(48.))
                        .px(Tokens::SPACE_12)
                        .py(px(5.))
                        .rounded(Tokens::RADIUS_LG)
                        .text_size(Tokens::TEXT_DETAIL_SMALL)
                        .line_height(px(22.))
                        .text_color(rgb(p.faint))
                        .cursor_text()
                        .hover(|el| el.bg(rgb(p.hover)))
                        .on_click(on_add.listener((root, BlockTarget::Append)))
                        .child(locale.text("add-block")),
                )
            })
    }
}
