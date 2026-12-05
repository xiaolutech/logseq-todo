use gpui::{App, ElementId, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{BlockFold, Task, TaskId};

use super::TaskAction;
use super::fold::FoldToggle;
use super::marker::{StatusCircle, StatusPill};
use super::open::OpenTask;
use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;

/// One source-ordered block, resolved by the composition boundary, not by the view.
pub(in crate::ui) struct OutlineRow {
    pub text: String,
    pub level: u32,
    pub task: Option<Task>,
    pub fold: BlockFold,
    pub expanded: Option<bool>,
}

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
        let p = self.palette;
        div()
            .debug_selector(|| "task-outline".into())
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(self.rows.into_iter().enumerate().map(|(index, row)| {
                let nested = row.level.saturating_sub(1);
                let mut line = div()
                    .id(("outline-row", index))
                    .ml(px(nested.min(3) as f32 * 18.))
                    .py(px(5.))
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .when(nested > 0, |el| {
                        el.pl_3().border_l_1().border_color(rgb(p.line))
                    })
                    .child(div().w(px(24.)).flex_shrink_0().when_some(
                        row.expanded,
                        |el, expanded| {
                            el.child(FoldToggle {
                                id: "toggle-outline",
                                expanded,
                                enabled: !self.busy,
                                compact: false,
                                locale: self.locale,
                                on_change: self
                                    .on_fold
                                    .map(move |expanded: bool| (row.fold.clone(), !expanded)),
                            })
                        },
                    ));
                if let Some(task) = row.task {
                    let id = task.id().clone();
                    let on_change = self.on_change.map(move |action| (id.clone(), action));
                    line = line
                        .child(StatusCircle {
                            status: task.status,
                            priority: task.priority(),
                            before: None,
                            enabled: !self.busy,
                            palette: p,
                            on_change: on_change.clone(),
                        })
                        .child(StatusPill {
                            status: task.status,
                            before: None,
                            enabled: !self.busy,
                            palette: p,
                            on_change,
                        })
                        .child(
                            div()
                                .id("zoom-subtask")
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .when(!task.is_active(), |el| el.text_color(rgb(p.muted)))
                                .when(task.status == TaskMarker::Done, |el| el.line_through())
                                .on_click(self.on_select.listener(task.id().clone()))
                                .child(rich_text(
                                    ElementId::named_usize("outline-task-text", index),
                                    task.title.clone(),
                                    p,
                                )),
                        )
                        .child(OpenTask {
                            dots: false,
                            locale: self.locale,
                            palette: p,
                            on_open: self.on_select.map(move |()| task.id().clone()),
                        });
                } else {
                    line = line
                        .child(
                            div()
                                .mt(px(9.))
                                .size(px(5.))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(rgb(p.faint)),
                        )
                        .child(div().flex_1().min_w_0().child(rich_text(
                            ElementId::named_usize("outline-text", index),
                            row.text,
                            p,
                        )));
                }
                line
            }))
    }
}
