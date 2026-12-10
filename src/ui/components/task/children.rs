use gpui::{
    App, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, rgb,
};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::tasks::status_group;

use super::TaskAction;
use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront, STEP};
use super::marker::StatusCircle;
use super::open::OpenTask;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// A nested task the list previews because it has no row of its own in this view.
///
/// It keeps the row's controls — the circle completes it, the title opens it — so a task read here
/// is not a dead line of text that has to be found in another view first.
pub(in crate::ui) struct PreviewTask {
    pub status: TaskMarker,
    pub priority: Option<Priority>,
    pub enabled: bool,
    pub on_complete: EventHandler<TaskAction>,
    pub on_open: EventHandler<()>,
}

/// One line of a task row's nested outline: a note, or a nested task with no row of its own.
pub(in crate::ui) struct PreviewLine {
    pub text: String,
    pub level: u32,
    pub task: Option<PreviewTask>,
}

/// The notes and nested tasks under a task, drawn as bullets of their own so they share the task
/// row's indent, hover controls and hit boxes. Nested tasks with a list row of their own are drawn
/// as that row instead.
#[derive(IntoElement)]
pub(in crate::ui) struct ChildPreview {
    /// The task row this preview hangs under; element ids and hover groups are derived from it.
    pub row: usize,
    pub lines: Vec<PreviewLine>,
    pub start: usize,
    pub hidden: usize,
    pub base_depth: usize,
    pub locale: Locale,
    pub palette: Palette,
    /// `⋯` on a note enters the task that owns it.
    pub on_open: EventHandler<()>,
}

impl RenderOnce for ChildPreview {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            row,
            lines,
            start,
            hidden,
            base_depth,
            locale,
            palette: p,
            on_open,
        } = self;

        let has_rows = !lines.is_empty();
        let lines = lines.into_iter().enumerate().map(|(index, line)| {
            let index = start + index;
            let group: SharedString = format!("bullet-{row}-{index}").into();
            // A note's head is a dot; a nested task keeps its own status circle, so the list reads
            // a finished subtask as finished rather than as one more note.
            let (marker, body, on_click, open) = match line.task {
                Some(task) => {
                    let closed = matches!(
                        status_group(task.status),
                        TaskMarker::Done | TaskMarker::Canceled
                    );
                    let marker = div()
                        .debug_selector(move || format!("task-child-complete-{index}"))
                        .child(StatusCircle {
                            status: task.status,
                            priority: task.priority,
                            before: None,
                            enabled: task.enabled,
                            palette: p,
                            on_change: task.on_complete.clone(),
                        })
                        .into_any_element();
                    let body = div()
                        .min_w_0()
                        .text_size(Tokens::TEXT_DETAIL_SMALL)
                        .line_height(px(21.))
                        .text_color(rgb(if closed { p.muted } else { p.ink }))
                        .when(closed, |el| el.line_through())
                        .child(BlockText {
                            name: format!("task-child-text-{index}").into(),
                            text: line.text,
                            clamp_prose: true,
                            locale,
                            palette: p,
                        })
                        .into_any_element();
                    (marker, body, Some(task.on_open.clone()), Some(task.on_open))
                }
                None => {
                    let marker = div()
                        .size(px(5.))
                        .mt(Tokens::SPACE_8)
                        .rounded_full()
                        .bg(rgb(p.faint));
                    let body = div()
                        .min_w_0()
                        .text_size(Tokens::TEXT_DETAIL_SMALL)
                        .line_height(px(21.))
                        .text_color(rgb(p.muted))
                        .child(BlockText {
                            name: format!("task-child-text-{index}").into(),
                            text: line.text,
                            clamp_prose: true,
                            locale,
                            palette: p,
                        })
                        .into_any_element();
                    (marker.into_any_element(), body, None, Some(on_open.clone()))
                }
            };
            let open = open.map(|on_open| {
                OpenTask {
                    locale,
                    palette: p,
                    dots: true,
                    on_open,
                }
                .into_any_element()
            });
            Bullet {
                id: ElementId::Name(format!("task-child-{row}-{index}").into()),
                debug: format!("task-child-{index}"),
                // The row already sits at its own depth; a level-1 note is one step further in.
                depth: line.level as usize,
                group: group.clone(),
                padding: 3.,
                selected: false,
                palette: p,
                front: BulletFront {
                    group,
                    open,
                    // A note's own children are not foldable in the list, so it gets no chevron.
                    fold: None,
                },
                marker,
                body,
                on_click,
            }
        });
        let more = (hidden > 0).then(|| {
            div()
                .ml(px(STEP))
                .pl(px(74.))
                .text_size(Tokens::TEXT_BODY)
                .line_height(px(18.))
                .text_color(rgb(p.faint))
                .child(locale.count("more-bullets", hidden))
        });
        let max_indent = if window.viewport_size().width < Tokens::NARROW_VIEWPORT_WIDTH {
            3
        } else {
            8
        };
        div()
            .debug_selector(|| "task-children".into())
            .ml(px(base_depth.min(max_indent) as f32 * STEP))
            .flex()
            .flex_col()
            .when(has_rows || hidden > 0, |el| el.pt(Tokens::SPACE_6))
            .children(lines)
            .children(more)
    }
}
