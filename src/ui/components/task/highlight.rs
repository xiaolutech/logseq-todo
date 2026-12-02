use std::ops::Range;

use gpui::{HighlightStyle, rgb};
use logseq_graph::document::{extract_page_refs, extract_tags};

use crate::ui::theme::{Palette, mixed_color};

pub(in crate::ui) fn title_highlights(
    title: &str,
    p: Palette,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let style = |color| HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    };
    let refs = extract_page_refs(title);
    let tags = extract_tags(title);
    let mut spans = Vec::new();
    let mut iter = title.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        let rest = &title[start..];
        let bracket = if rest.starts_with("#[[") { 3 } else { 2 };
        if (rest.starts_with("[[") || rest.starts_with("#[["))
            && let Some(end) = rest[bracket..]
                .find("]]")
                .map(|offset| start + bracket + offset)
        {
            let content = &title[start + bracket..end];
            if bracket == 3 && tags.iter().any(|tag| tag == content) {
                spans.push((start..end + 2, style(p.green)));
            } else if bracket == 2
                && refs.iter().any(|name| {
                    content
                        .split(['|', ']'])
                        .next()
                        .is_some_and(|target| name.eq_ignore_ascii_case(target.trim()))
                })
            {
                spans.extend([
                    (start..start + 2, style(mixed_color(p.canvas, p.link, 0.4))),
                    (start + 2..end, style(p.link)),
                    (end..end + 2, style(mixed_color(p.canvas, p.link, 0.4))),
                ]);
            }
            while iter.next_if(|(i, _)| *i < end + 2).is_some() {}
        } else if ch == '#'
            && !title[..start]
                .ends_with(|ch: char| ch.is_alphanumeric() || ch == '_' || ch == '#' || ch == '[')
        {
            let mut end = start + 1;
            while let Some((i, ch)) =
                iter.next_if(|(_, ch)| ch.is_alphanumeric() || *ch == '_' || *ch == '-')
            {
                end = i + ch.len_utf8();
            }
            if tags.iter().any(|tag| tag == &title[start + 1..end]) {
                spans.push((start..end, style(p.green)));
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_markers_without_splitting_utf8() {
        let title = "试试看 [[Home]] #测试 #[[Multi word]] and C#";
        let spans = title_highlights(title, Palette::new(false));
        assert_eq!(
            spans
                .into_iter()
                .map(|(range, _)| &title[range])
                .collect::<Vec<_>>(),
            ["[[", "Home", "]]", "#测试", "#[[Multi word]]"]
        );
    }
}
