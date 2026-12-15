use gpui::{
    AnyElement, App, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
    rgb,
};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{BlockFold, Task, TaskId};

use super::TaskAction;
use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront};
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::open::OpenTask;
use super::title::{rich_text, terminal_title_color};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// One source-ordered block, resolved by the composition boundary, not by the view.
pub(in crate::ui) struct OutlineRow {
    pub text: String,
    pub level: u32,
    pub task: Option<Task>,
    pub fold: BlockFold,
    pub expanded: Option<bool>,
}

/// The zoom page's outline. It is the list's bullet with the page's own markers, so a nested block
/// here steps in and reveals its controls exactly like a row in the list does.
#[derive(IntoElement)]
pub(super) struct TaskOutline {
    pub rows: Vec<OutlineRow>,
    pub busy: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_select: EventHandler<TaskId>,
    pub on_change: EventHandler<(TaskId, TaskAction)>,
    pub on_fold: EventHandler<(BlockFold, bool)>,
}

impl RenderOnce for TaskOutline {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            rows,
            busy,
            locale,
            palette: p,
            on_select,
            on_change,
            on_fold,
        } = self;
        div()
            .debug_selector(|| "task-outline".into())
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_2)
            .children(rows.into_iter().enumerate().map(move |(index, row)| {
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
                let (marker, body, on_click): (AnyElement, AnyElement, Option<EventHandler<()>>) =
                    match row.task.as_ref() {
                        Some(task) => {
                            let id = task.id().clone();
                            let change = on_change.map({
                                let id = id.clone();
                                move |action| (id.clone(), action)
                            });
                            let marker = StatusCircle {
                                status: task.status,
                                priority: task.priority(),
                                before: None,
                                enabled: !busy,
                                palette: p,
                                on_change: change.clone(),
                            }
                            .into_any_element();
                            let body = div()
                                .flex()
                                .items_start()
                                .gap(Tokens::SPACE_8)
                                .child(StatusPill {
                                    status: task.status,
                                    before: None,
                                    enabled: !busy,
                                    palette: p,
                                    on_change: change,
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(Tokens::TEXT_DETAIL_SMALL)
                                        .line_height(px(22.))
                                        .when_some(
                                            terminal_title_color(task.status, p),
                                            |el, tone| el.text_color(rgb(tone)),
                                        )
                                        .when(task.status == TaskMarker::Done, |el| {
                                            el.line_through()
                                        })
                                        .child(rich_text(
                                            ElementId::named_usize("outline-task-text", index),
                                            task.title.clone(),
                                            p,
                                        ))
                                        .when(!task.directives().is_empty(), |el| {
                                            el.child(BlockText {
                                                name: format!("outline-task-directives-{index}")
                                                    .into(),
                                                text: task.directives().to_owned(),
                                                clamp_prose: false,
                                                locale,
                                                palette: p,
                                            })
                                        }),
                                )
                                .into_any_element();
                            let select = on_select.map(move |()| id.clone());
                            (marker, body, Some(select))
                        }
                        None => {
                            let marker = div()
                                .size(px(5.))
                                .mt(Tokens::SPACE_8)
                                .rounded_full()
                                .bg(rgb(p.faint))
                                .into_any_element();
                            let body = div()
                                .text_size(Tokens::TEXT_DETAIL_SMALL)
                                .line_height(px(22.))
                                .child(BlockText {
                                    name: format!("outline-text-{index}").into(),
                                    text: row.text,
                                    clamp_prose: false,
                                    locale,
                                    palette: p,
                                })
                                .into_any_element();
                            (marker, body, None)
                        }
                    };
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
            }))
    }
}
