//! Logseq block text flattened into one display string.
//!
//! The graph stores inline Markdown (`**bold**`, `[[page]]`, `#tag`, `[label](url)`, …); the
//! list and the zoom show the reader the text with the syntax applied, not the syntax itself.
//! This module owns that translation: it strips the markers, records the style spans, and
//! remembers which spans open a URL. Layout and interaction stay in `title.rs`.

use std::ops::Range;

use gpui::{
    FontStyle, FontWeight, HighlightStyle, SharedString, StrikethroughStyle, UnderlineStyle, px,
    rgb,
};

use crate::ui::theme::{Palette, mixed_color};

/// A span of the rendered text that opens an external URL.
pub(in crate::ui) struct Link {
    pub range: Range<usize>,
    pub url: String,
}

/// The rendered string and everything laid over it.
pub(in crate::ui) struct Inline {
    pub text: String,
    pub highlights: Vec<(Range<usize>, HighlightStyle)>,
    /// Spans that should use the monospace family (inline code and block references).
    pub monospace: Vec<(Range<usize>, SharedString)>,
    pub links: Vec<Link>,
}

/// Renders Logseq inline Markdown. Unmatched markers stay literal, so a half-written block
/// never loses characters; nesting inside emphasis is left as text rather than guessed at.
pub(in crate::ui) fn render_inline(source: &str, p: Palette) -> Inline {
    let mut text = String::with_capacity(source.len());
    let mut highlights = Vec::new();
    let mut monospace = Vec::new();
    let mut links = Vec::new();

    let colored = |color| HighlightStyle {
        color: Some(rgb(color).into()),
        ..Default::default()
    };
    let mono = || SharedString::from("monospace");

    let mut index = 0;
    while index < source.len() {
        let rest = &source[index..];
        let start = text.len();

        // Inline code first: markers inside backticks stay literal.
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            text.push_str(&after[..end]);
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    color: Some(rgb(p.ink).into()),
                    background_color: Some(rgb(mixed_color(p.canvas, p.ink, 0.06)).into()),
                    ..Default::default()
                },
            ));
            monospace.push((start..text.len(), mono()));
            index += 1 + end + 1;
            continue;
        }

        // `#[[multi word]]` keeps one `#` and loses the brackets.
        if let Some(after) = rest.strip_prefix("#[[")
            && let Some(end) = after.find("]]")
        {
            text.push('#');
            text.push_str(&after[..end]);
            highlights.push((start..text.len(), colored(p.green)));
            index += 3 + end + 2;
            continue;
        }

        // `#tag`, unless the `#` is part of a word like `C#`.
        if rest.starts_with('#')
            && !source[..index]
                .ends_with(|ch: char| ch.is_alphanumeric() || ch == '_' || ch == '#' || ch == '[')
            && let Some(end) = tag_name(&rest[1..])
        {
            text.push('#');
            text.push_str(&rest[1..1 + end]);
            highlights.push((start..text.len(), colored(p.green)));
            index += 1 + end;
            continue;
        }

        // `[[page]]` and `[[page|alias]]`; the alias is what the reader sees.
        if let Some(after) = rest.strip_prefix("[[")
            && let Some(end) = after.find("]]")
        {
            let inner = &after[..end];
            let display = inner
                .split_once('|')
                .map_or(inner.trim(), |(_, alias)| alias.trim());
            text.push_str(display);
            highlights.push((start..text.len(), colored(p.link)));
            index += 2 + end + 2;
            continue;
        }

        // `((block-id))`: keep the parentheses, shorten the id, mute it.
        if let Some(after) = rest.strip_prefix("((")
            && let Some(end) = after.find("))")
        {
            text.push_str("((");
            text.push_str(&short_id(after[..end].trim()));
            text.push_str("))");
            highlights.push((start..text.len(), colored(p.muted)));
            monospace.push((start..text.len(), mono()));
            index += 2 + end + 2;
            continue;
        }

        // `[label](https://url)`: the label is shown, the URL is the target.
        if rest.starts_with('[')
            && !rest.starts_with("[[")
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            let url = &rest[close + 2..close + 2 + end];
            if !label.contains(['[', ']']) && is_external(url) {
                text.push_str(label);
                let range = start..text.len();
                highlights.push((range.clone(), link_style(p)));
                links.push(Link {
                    range,
                    url: url.to_owned(),
                });
                index += close + 2 + end + 1;
                continue;
            }
        }

        // `**bold**`.
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
        {
            text.push_str(&after[..end]);
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            ));
            index += 4 + end;
            continue;
        }

        // `~~struck~~`.
        if let Some(after) = rest.strip_prefix("~~")
            && let Some(end) = after.find("~~")
        {
            text.push_str(&after[..end]);
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                },
            ));
            index += 4 + end;
            continue;
        }

        // `==highlighted==`.
        if let Some(after) = rest.strip_prefix("==")
            && let Some(end) = after.find("==")
        {
            text.push_str(&after[..end]);
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    background_color: Some(rgb(mixed_color(p.canvas, p.amber, 0.18)).into()),
                    ..Default::default()
                },
            ));
            index += 4 + end;
            continue;
        }

        // `*italic*` and `_italic_`.
        if let Some((marker, close)) = italic(rest, index, source) {
            text.push_str(&rest[marker..close]);
            highlights.push((
                start..text.len(),
                HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
            ));
            index += close + marker;
            continue;
        }

        // A bare URL, shown without its scheme so it does not dominate the line.
        if (rest.starts_with("http://") || rest.starts_with("https://"))
            && let Some(end) = bare_url_end(rest)
        {
            let url = &rest[..end];
            text.push_str(short_url(url));
            let range = start..text.len();
            highlights.push((range.clone(), link_style(p)));
            links.push(Link {
                range,
                url: url.to_owned(),
            });
            index += end;
            continue;
        }

        // One character at a time keeps every slice on a UTF-8 boundary.
        let ch = rest.chars().next().expect("rest is non-empty");
        text.push(ch);
        index += ch.len_utf8();
    }

    Inline {
        text,
        highlights,
        monospace,
        links,
    }
}

fn colored_underline(p: Palette) -> UnderlineStyle {
    UnderlineStyle {
        thickness: px(1.),
        color: Some(rgb(p.link).into()),
        wavy: false,
    }
}

fn link_style(p: Palette) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(p.link).into()),
        underline: Some(colored_underline(p)),
        ..Default::default()
    }
}

fn is_external(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// The byte length of a tag name starting at `rest`.
fn tag_name(rest: &str) -> Option<usize> {
    let end = rest
        .char_indices()
        .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_' || *ch == '-'))
        .map_or(rest.len(), |(index, _)| index);
    (end > 0).then_some(end)
}

/// `*text*` or `_text_`: returns the marker length and the closing marker's offset in `rest`.
fn italic(rest: &str, index: usize, source: &str) -> Option<(usize, usize)> {
    let previous_is_word = source[..index]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == '_');

    for marker in ['*', '_'] {
        if !rest.starts_with(marker) {
            continue;
        }
        if marker == '_' && previous_is_word {
            return None;
        }
        let after = &rest[1..];
        if after.is_empty() || after.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        let close = after.find(marker)?;
        if close == 0 {
            return None;
        }
        if marker == '_'
            && after[close + 1..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
        {
            return None;
        }
        return Some((1, close + 1));
    }
    None
}

fn bare_url_end(rest: &str) -> Option<usize> {
    let end = rest
        .char_indices()
        .find(|(_, ch)| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '，' | '。' | '；' | '、' | ')' | ']' | '}' | '>' | '"' | '\''
                )
        })
        .map_or(rest.len(), |(index, _)| index);
    (end > 0).then_some(end)
}

fn short_url(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .trim_end_matches('/')
}

fn short_id(id: &str) -> String {
    let mut chars = id.chars();
    let head: String = chars.by_ref().take(8).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(source: &str) -> Inline {
        render_inline(source, Palette::new(false))
    }

    #[test]
    fn strips_emphasis_markers_and_keeps_the_text() {
        let inline = rendered("**粗体** 和 *斜体* 与 `code` 还有 ~~旧~~ ==高亮==");
        assert_eq!(inline.text, "粗体 和 斜体 与 code 还有 旧 高亮");
        assert_eq!(inline.highlights.len(), 5);
    }

    #[test]
    fn renders_refs_tags_and_blocks_without_their_syntax() {
        let inline = rendered("见 [[页面|别名]] 和 #标签 与 #[[多词标签]] 及 ((6b1168d3))");
        assert_eq!(inline.text, "见 别名 和 #标签 与 #多词标签 及 ((6b1168d3))");
    }

    #[test]
    fn links_are_byte_ranges_into_the_rendered_text() {
        let inline = rendered("看 [文档](https://example.com) 和 https://example.com/a");
        assert_eq!(inline.text, "看 文档 和 example.com/a");
        assert_eq!(inline.links.len(), 2);
        assert_eq!(&inline.text[inline.links[0].range.clone()], "文档");
        assert_eq!(inline.links[0].url, "https://example.com");
        assert_eq!(&inline.text[inline.links[1].range.clone()], "example.com/a");
        assert_eq!(inline.links[1].url, "https://example.com/a");
    }

    #[test]
    fn c_sharp_is_not_a_tag() {
        let inline = rendered("C# 和 #tag");
        assert_eq!(inline.text, "C# 和 #tag");
        assert_eq!(inline.highlights.len(), 1);
    }

    #[test]
    fn unmatched_markers_stay_literal() {
        let inline = rendered("**未闭合 和 `code");
        assert_eq!(inline.text, "**未闭合 和 `code");
        assert!(inline.highlights.is_empty());
    }

    #[test]
    fn underscores_inside_words_are_not_italic() {
        let inline = rendered("snake_case_name 和 _斜体_");
        assert_eq!(inline.text, "snake_case_name 和 斜体");
        assert_eq!(inline.highlights.len(), 1);
    }

    #[test]
    fn long_block_ids_are_shortened() {
        let inline = rendered("((6b1168d3-613c-4f37-9b6d-39db08e56cb7))");
        assert_eq!(inline.text, "((6b1168d3…))");
    }
}
