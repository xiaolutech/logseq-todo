use gpui::{App, IntoElement, RenderOnce, StyledText, Window, div, prelude::*, px, rgb};

use super::highlight::title_highlights;
use crate::ui::theme::Palette;

/// Logseq block text with its `[[refs]]` and `#tags` highlighted.
pub(super) fn rich_text(text: String, p: Palette) -> StyledText {
    let highlights = title_highlights(&text, p);
    StyledText::new(text).with_highlights(highlights)
}

/// A task title: muted once the task is no longer active and struck through when done.
#[derive(IntoElement)]
pub(super) struct TaskTitle {
    pub text: String,
    pub active: bool,
    pub done: bool,
    pub palette: Palette,
}

impl RenderOnce for TaskTitle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        div()
            .debug_selector(|| "task-title".into())
            .min_w_0()
            // The status pill is absolutely positioned to the left of this text.
            .pl(px(48.))
            .line_clamp(2)
            .text_size(px(15.))
            .line_height(px(24.))
            .when(!self.active, |el| el.text_color(rgb(p.muted)))
            .when(self.done, |el| el.line_through())
            .child(rich_text(self.text, p))
    }
}
