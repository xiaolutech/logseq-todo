use gpui::{
    AnyElement, App, ElementId, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px,
    rgb,
};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::TaskId;

use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;

/// One ancestor block of the zoomed task; a task ancestor can be zoomed into.
#[derive(Clone)]
pub(in crate::ui) struct Crumb {
    pub text: String,
    pub task: Option<(TaskId, TaskMarker)>,
}

/// The outline path to the zoomed task: its page, then its ancestor blocks, nearest last.
#[derive(IntoElement)]
pub(super) struct TaskSource {
    pub page: String,
    pub trail: Vec<Crumb>,
    pub locale: Locale,
    pub palette: Palette,
    pub on_select: EventHandler<TaskId>,
}

/// Ancestors shown before the rest of a long trail folds into an ellipsis.
const SHOWN_ANCESTORS: usize = 2;

impl RenderOnce for TaskSource {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let crumb = || {
            div()
                .flex()
                .items_center()
                .gap(Tokens::SPACE_4)
                .min_w_0()
                .max_w(px(220.))
                .flex_shrink(1.)
        };
        let mut crumbs: Vec<AnyElement> = vec![
            crumb()
                .debug_selector(|| "task-trail-page".into())
                .child(glyph("icons/file-text.svg", 12., p.faint))
                .child(div().min_w_0().truncate().child(rich_text(
                    ElementId::named_usize("task-trail-page-text", 0),
                    self.page,
                    p,
                )))
                .into_any_element(),
        ];
        let hidden = self.trail.len().saturating_sub(SHOWN_ANCESTORS);
        if hidden > 0 {
            crumbs.push(
                div()
                    .debug_selector(|| "task-trail-more".into())
                    .text_color(rgb(p.faint))
                    .child("…")
                    .into_any_element(),
            );
        }
        for (index, ancestor) in self.trail.into_iter().enumerate().skip(hidden) {
            let text = if ancestor.text.is_empty() {
                self.locale.text("untitled-block")
            } else {
                ancestor.text
            };
            crumbs.push(match ancestor.task {
                Some((id, status)) => crumb()
                    .id(ElementId::named_usize("task-trail", index))
                    .debug_selector(|| "task-trail-task".into())
                    .px(Tokens::SPACE_4)
                    .rounded(Tokens::RADIUS_MD)
                    .text_color(rgb(p.ink))
                    .cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)).text_color(rgb(p.link)))
                    .on_click(self.on_select.listener(id))
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(Tokens::SPACE_4)
                            .h(px(14.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(p.line))
                            .text_size(px(9.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.muted))
                            .child(status.as_str()),
                    )
                    .child(div().min_w_0().truncate().child(rich_text(
                        ElementId::named_usize("task-trail-text", index),
                        text,
                        p,
                    )))
                    .into_any_element(),
                None => crumb()
                    .text_color(rgb(p.faint))
                    .child(div().min_w_0().truncate().child(rich_text(
                        ElementId::named_usize("task-trail-text", index),
                        text,
                        p,
                    )))
                    .into_any_element(),
            });
        }
        let mut row = div()
            .debug_selector(|| "task-trail".into())
            .flex()
            .min_w_0()
            .items_center()
            .gap(Tokens::SPACE_6)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(Tokens::TEXT_BODY)
            .text_color(rgb(p.muted));
        for (index, crumb) in crumbs.into_iter().enumerate() {
            if index > 0 {
                row = row.child(div().flex_shrink_0().text_color(rgb(p.faint)).child("›"));
            }
            row = row.child(crumb);
        }
        row
    }
}
