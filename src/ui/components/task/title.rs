use gpui::{
    AnyElement, App, ElementId, InteractiveText, IntoElement, RenderOnce, StyledText, Window, div,
    prelude::*, px, rgb,
};
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::status_group;

use super::highlight::{Inline, render_inline};
use crate::ui::theme::{Palette, Tokens, mixed_color};

/// Logseq block text with its inline Markdown rendered and its external links clickable.
///
/// Text without links stays a plain `StyledText`: `InteractiveText` installs a hover listener
/// that notifies the view on every pointer move, which a long list should not pay for.
pub(super) fn rich_text(id: ElementId, source: String, p: Palette) -> AnyElement {
    rich_inline(id, render_inline(&source, p))
}

/// The element for block text whose inline Markdown is already parsed.
pub(super) fn rich_inline(id: ElementId, inline: Inline) -> AnyElement {
    let styled = StyledText::new(inline.text)
        .with_highlights(inline.highlights)
        .with_font_family_overrides(inline.monospace);
    if inline.links.is_empty() {
        return styled.into_any_element();
    }
    let ranges: Vec<_> = inline.links.iter().map(|link| link.range.clone()).collect();
    let links = inline.links;
    InteractiveText::new(id, styled)
        .on_click(ranges, move |clicked, _window, cx| {
            if let Some(link) = links.get(clicked) {
                // The row body also listens for a click; a link opens the URL, not the zoom.
                cx.stop_propagation();
                cx.open_url(&link.url);
            }
        })
        .into_any_element()
}

pub(super) fn style_terminal_title<E: Styled>(el: E, status: TaskMarker, p: Palette) -> E {
    match status_group(status) {
        TaskMarker::Done => el.text_color(rgb(mixed_color(p.muted, p.ink, 0.24))),
        TaskMarker::Canceled => el.text_color(rgb(p.muted)),
        _ => return el,
    }
    .line_through()
}

/// A task title: muted and struck through once done or canceled.
#[derive(IntoElement)]
pub(super) struct TaskTitle {
    pub id: ElementId,
    pub text: String,
    pub status: TaskMarker,
    pub palette: Palette,
}

impl RenderOnce for TaskTitle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        div()
            .debug_selector(|| "task-title".into())
            .min_w_0()
            .line_clamp(2)
            .text_size(Tokens::TEXT_TITLE)
            .line_height(px(24.))
            .map(|el| style_terminal_title(el, self.status, p))
            .child(rich_text(self.id, self.text, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_titles_are_struck_through_with_distinct_colors() {
        for p in [Palette::new(false), Palette::new(true)] {
            let mut done = style_terminal_title(div(), TaskMarker::Done, p);
            let done = &done.style().text;
            assert!(done.strikethrough.is_some());

            for status in [TaskMarker::Canceled, TaskMarker::Cancelled] {
                let mut canceled = style_terminal_title(div(), status, p);
                let canceled = &canceled.style().text;
                assert!(canceled.strikethrough.is_some());
                assert_eq!(canceled.color, Some(rgb(p.muted).into()));
                assert_ne!(canceled.color, done.color);
            }

            let mut todo = style_terminal_title(div(), TaskMarker::Todo, p);
            assert!(todo.style().text.strikethrough.is_none());
        }
    }
}
