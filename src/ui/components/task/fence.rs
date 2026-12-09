//! Markdown fenced code blocks inside a block's text.
//!
//! `logseq_graph::document::content_sections` keeps directives inside a fence literal, but it
//! hands the fence back as ordinary text, delimiters included. Inline Markdown then reads the
//! single backticks of a template literal as code spans and eats them. This module cuts the text
//! at its fences first, so the body never reaches the inline parser; `block_text.rs` paints it
//! verbatim.
//!
//! The rules follow CommonMark where a reader would notice: three or more backticks or tildes open
//! a fence, an info string may follow (a backtick fence's info string may not hold a backtick, or
//! the line is inline code and not a fence), and the closing fence uses the same character at
//! least as long, with nothing but spaces or tabs after it. An unclosed fence runs to the end of
//! the block, so a half-written code block never loses or reinterprets its tail.

use std::ops::Range;

/// A block text cut at its fenced code blocks.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::ui) enum Segment<'a> {
    /// Text outside any fence, with its byte range in the block.
    Prose { range: Range<usize>, text: &'a str },
    /// A fenced code block, its delimiters removed.
    Code { range: Range<usize>, text: &'a str },
}

impl<'a> Segment<'a> {
    /// Where the segment sits in the block, delimiters included for code.
    pub(in crate::ui) fn range(&self) -> &Range<usize> {
        match self {
            Self::Prose { range, .. } | Self::Code { range, .. } => range,
        }
    }

    /// The characters this segment shows: prose as written, code without its delimiters.
    pub(in crate::ui) fn text(&self) -> &'a str {
        match self {
            Self::Prose { text, .. } | Self::Code { text, .. } => text,
        }
    }
}

/// Cut `text` at its fences, in order. The segments cover the text without gaps.
pub(in crate::ui) fn segments(text: &str) -> Vec<Segment<'_>> {
    let mut segments = Vec::new();
    let mut prose_start = 0;
    let mut cursor = 0;
    while cursor < text.len() {
        let opening_end = line_end(text, cursor);
        let Some(opening) = Fence::opening(&text[cursor..opening_end]) else {
            cursor = opening_end;
            continue;
        };

        // The first line that closes the fence ends the body; without one the body runs to the
        // end of the block.
        let body_start = opening_end;
        let mut body_end = text.len();
        let mut fence_end = text.len();
        let mut scan = body_start;
        while scan < text.len() {
            let end = line_end(text, scan);
            if opening.closes(&text[scan..end]) {
                body_end = scan;
                fence_end = end;
                break;
            }
            scan = end;
        }

        push_prose(&mut segments, text, prose_start, cursor);
        segments.push(Segment::Code {
            range: cursor..fence_end,
            text: &text[body_start..body_end],
        });
        cursor = fence_end;
        prose_start = fence_end;
    }
    push_prose(&mut segments, text, prose_start, text.len());
    segments
}

fn push_prose<'a>(segments: &mut Vec<Segment<'a>>, text: &'a str, start: usize, end: usize) {
    if start < end {
        segments.push(Segment::Prose {
            range: start..end,
            text: &text[start..end],
        });
    }
}

/// The index just past the line starting at `at`, its line ending included.
fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |offset| at + offset + 1)
}

/// A line whose marker character and run length decide what closes it.
struct Fence {
    marker: u8,
    length: usize,
}

impl Fence {
    /// The fence `line` opens, if it opens one.
    fn opening(line: &str) -> Option<Self> {
        let line = line.trim_end_matches(['\r', '\n']);
        let content = line.trim_start_matches([' ', '\t']);
        let marker = *content.as_bytes().first()?;
        if marker != b'`' && marker != b'~' {
            return None;
        }
        let length = content
            .as_bytes()
            .iter()
            .take_while(|byte| **byte == marker)
            .count();
        if length < 3 {
            return None;
        }
        // A backtick fence's info string may not hold a backtick: the line is inline code then,
        // not the start of a block.
        if marker == b'`' && content.as_bytes()[length..].contains(&b'`') {
            return None;
        }
        Some(Self { marker, length })
    }

    /// Whether `line` closes this fence.
    fn closes(&self, line: &str) -> bool {
        let line = line.trim_end_matches(['\r', '\n']);
        let content = line.trim_start_matches([' ', '\t']);
        let bytes = content.as_bytes();
        let length = bytes
            .iter()
            .take_while(|byte| **byte == self.marker)
            .count();
        length >= self.length
            && bytes[length..]
                .iter()
                .all(|byte| matches!(byte, b' ' | b'\t'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(text: &str) -> Vec<Segment<'_>> {
        segments(text)
    }

    #[test]
    fn a_fence_cuts_the_text_around_it() {
        let text = "before\n```js\nconst name = `Ada`;\n```\nafter\n";
        assert_eq!(
            ranges(text),
            [
                Segment::Prose {
                    range: 0..7,
                    text: "before\n"
                },
                Segment::Code {
                    range: 7..37,
                    text: "const name = `Ada`;\n"
                },
                Segment::Prose {
                    range: 37..43,
                    text: "after\n"
                },
            ]
        );
    }

    #[test]
    fn a_longer_closing_fence_and_indentation_still_close() {
        let text = "````js\n  code\n   `````  \ntail";
        assert_eq!(
            ranges(text),
            [
                Segment::Code {
                    range: 0..25,
                    text: "  code\n"
                },
                Segment::Prose {
                    range: 25..29,
                    text: "tail"
                },
            ]
        );
    }

    #[test]
    fn tildes_are_fences_and_do_not_close_on_backticks() {
        let text = "~~~\n```\n~~~\n";
        assert_eq!(
            ranges(text),
            [Segment::Code {
                range: 0..12,
                text: "```\n"
            }]
        );
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end() {
        let text = "before\n```js\nlet a = 1;\nstill **inside**\n";
        assert_eq!(
            ranges(text),
            [
                Segment::Prose {
                    range: 0..7,
                    text: "before\n"
                },
                Segment::Code {
                    range: 7..41,
                    text: "let a = 1;\nstill **inside**\n"
                },
            ]
        );
    }

    #[test]
    fn crlf_lines_keep_their_endings_in_the_body() {
        let text = "```js\r\nlet a = `b`;\r\n```\r\nafter";
        assert_eq!(
            ranges(text),
            [
                Segment::Code {
                    range: 0..26,
                    text: "let a = `b`;\r\n"
                },
                Segment::Prose {
                    range: 26..31,
                    text: "after"
                },
            ]
        );
    }

    #[test]
    fn inline_code_is_not_a_fence() {
        assert_eq!(
            ranges("run `cargo test` now"),
            [Segment::Prose {
                range: 0..20,
                text: "run `cargo test` now"
            }]
        );
        // A backtick in the info string keeps the line inline code, as CommonMark says.
        assert_eq!(
            ranges("```:custom-css-url \"x\"``` \nnext"),
            [Segment::Prose {
                range: 0..31,
                text: "```:custom-css-url \"x\"``` \nnext"
            }]
        );
    }

    #[test]
    fn two_fences_in_one_block_keep_their_own_segments() {
        let text = "```a\none\n```\nmid\n```b\ntwo\n```\n";
        let kinds: Vec<_> = ranges(text)
            .into_iter()
            .map(|segment| match segment {
                Segment::Prose { text, .. } => format!("prose:{text:?}"),
                Segment::Code { text, .. } => format!("code:{text:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            ["code:\"one\\n\"", "prose:\"mid\\n\"", "code:\"two\\n\""]
        );
    }

    #[test]
    fn segments_cover_the_text_without_gaps() {
        let text = "one\n~~~\ntwo\n~~~\nthree\n```\nfour";
        let mut at = 0;
        for segment in ranges(text) {
            let range = match segment {
                Segment::Prose { range, .. } | Segment::Code { range, .. } => range,
            };
            assert_eq!(range.start, at, "a gap before {range:?}");
            at = range.end;
        }
        assert_eq!(at, text.len());
    }
}
