use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_todo::tasks::ChildBullet;

use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::theme::Palette;

/// A compact, single-level note preview. Nested tasks have their own list rows.
#[derive(IntoElement)]
pub(super) struct ChildPreview {
    pub children: Vec<ChildBullet>,
    pub compact: bool,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for ChildPreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        /// Direct bullets shown before the summary line.
        const MAX: usize = 2;
        let p = self.palette;
        let children: Vec<_> = self
            .children
            .into_iter()
            .filter(|child| child.level() == 1)
            .collect();
        let shown = children.len().min(MAX);
        let hidden = children.len() - shown;
        let (text_size, line_height) = if self.compact {
            (12.0, 18.0)
        } else {
            (12.5, 19.0)
        };
        let lines = children.into_iter().take(shown).map(move |child| {
            div()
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
            .flex()
            .flex_col()
            .text_size(px(text_size))
            .line_height(px(line_height))
            .text_color(rgb(p.muted))
            .children(lines)
            .children(more)
    }
}
