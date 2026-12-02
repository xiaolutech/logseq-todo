use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_todo::tasks::ChildBullet;

use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::appearance::theme::Palette;

/// The nested bullets under a task, indented by level and capped so one deep subtree cannot
/// dominate the list. Nested task blocks are absent from `Task::children`: each has its own row.
#[derive(IntoElement)]
pub(super) struct ChildPreview {
    pub children: Vec<ChildBullet>,
    pub compact: bool,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for ChildPreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        /// Deepest subtree shown; the rest is summarized on the last line.
        const MAX: usize = 8;
        let p = self.palette;
        let shown = self.children.len().min(MAX);
        let hidden = self.children.len() - shown;
        let (text_size, line_height) = if self.compact {
            (12.0, 18.0)
        } else {
            (12.5, 19.0)
        };
        let lines = self.children.into_iter().take(shown).map(move |child| {
            let indent = (child.level().saturating_sub(1) as f32) * 14.;
            div()
                .pl(px(indent))
                .flex()
                .min_w_0()
                .items_start()
                .gap(px(4.))
                .child(div().flex_shrink_0().child("•"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(rich_text(child.text().to_owned(), p)),
                )
        });
        let more = (hidden > 0).then(|| {
            div()
                .pl(px(14.))
                .child(self.locale.count("more-bullets", hidden))
        });
        div()
            .debug_selector(|| "task-children".into())
            .ml(px(2.))
            .pl(px(12.))
            .border_l_1()
            .border_color(rgb(p.line))
            .flex()
            .flex_col()
            .text_size(px(text_size))
            .line_height(px(line_height))
            .text_color(rgb(p.faint))
            .children(lines)
            .children(more)
    }
}
