use gpui::{App, ElementId, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_todo::tasks::ChildBullet;

use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::theme::Palette;

/// Child notes hang under their task as an outline. Nested tasks have their own list rows.
#[derive(IntoElement)]
pub(super) struct ChildPreview {
    pub children: Vec<ChildBullet>,
    pub compact: bool,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for ChildPreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            children,
            compact,
            locale,
            palette: p,
        } = self;

        // Compact keeps the old two-direct-bullet budget; comfortable shows the whole outline.
        // The summary counts every bullet the preview leaves out, nested ones included.
        let mut shown_direct = 0usize;
        let mut hidden = 0usize;
        let mut visible = Vec::new();
        for child in children {
            if child.level() == 1 {
                if compact && shown_direct >= 2 {
                    hidden += 1;
                    continue;
                }
                shown_direct += 1;
            } else if compact {
                hidden += 1;
                continue;
            }
            visible.push(child);
        }

        let has_rows = !visible.is_empty();
        let lines = visible.into_iter().enumerate().map(|(index, child)| {
            let indent = child.level().saturating_sub(1) as f32 * 22.;
            div()
                .debug_selector(move || format!("task-child-{index}"))
                .ml(px(indent))
                .pl(px(22.))
                .py(px(2.))
                .relative()
                .child(
                    // The rail runs past the row's padding so consecutive bullets read as one
                    // continuous guide instead of a dashed line.
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(-2.))
                        .bottom(px(-2.))
                        .w(px(1.))
                        .bg(rgb(p.line)),
                )
                .flex()
                .items_start()
                .gap(px(9.))
                .child(
                    div()
                        .size(px(5.))
                        .mt(px(8.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(rgb(p.faint)),
                )
                .child(
                    div()
                        .min_w_0()
                        .line_clamp(2)
                        .text_size(px(13.5))
                        .line_height(px(21.))
                        .text_color(rgb(p.muted))
                        .child(rich_text(
                            ElementId::named_usize("task-child-text", index),
                            child.text().to_owned(),
                            p,
                        )),
                )
        });
        let more = (hidden > 0).then(|| {
            div()
                .pl(px(22.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(rgb(p.faint))
                .child(locale.count("more-bullets", hidden))
        });
        div()
            .debug_selector(|| "task-children".into())
            .flex()
            .flex_col()
            .when(has_rows || hidden > 0, |el| el.pt(px(6.)))
            .children(lines)
            .children(more)
    }
}
