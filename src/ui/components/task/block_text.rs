use std::ops::Range;

use gpui::{
    AnyElement, App, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Window, div,
    prelude::*, px, rgb,
};
use gpui_component::Icon;
use logseq_graph::document::{ContentSection, DirectiveBlock, DirectiveKind, content_sections};

use super::fence::{self, Segment};
use super::highlight::{Inline, render_inline};
use super::title::rich_inline;
use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens, mix, mixed_color};

#[derive(IntoElement)]
pub(in crate::ui) struct BlockText {
    /// Names every element this block draws. Children derive their ids from it, so two blocks on
    /// one screen cannot collide and a block copied twice keeps its own subtree apart.
    pub name: SharedString,
    pub text: String,
    pub clamp_prose: bool,
    pub locale: Locale,
    pub palette: Palette,
}

impl BlockText {
    /// A whole block, the way a list row draws it: prose with its inline Markdown applied.
    pub(in crate::ui) fn new(
        name: impl Into<SharedString>,
        text: impl Into<String>,
        locale: Locale,
        palette: Palette,
    ) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            clamp_prose: false,
            locale,
            palette,
        }
    }

    /// Keep the prose to two lines, for a block shown as a summary rather than read.
    pub(in crate::ui) fn clamped(mut self) -> Self {
        self.clamp_prose = true;
        self
    }
}

/// One piece of a block's text, in the order the reader sees it.
///
/// [`BlockText`] paints these, and the tests read them, so what a block shows is decided here
/// rather than in the layout below.
pub(in crate::ui) enum Piece<'a> {
    /// Text outside a fence, with its inline Markdown already applied.
    Prose {
        /// Where the piece starts in the block, for the element id.
        at: usize,
        inline: Inline,
    },
    /// A fenced code block's body, verbatim, its delimiters removed.
    Code {
        /// Where the fence starts in the block, for the element id.
        at: usize,
        body: &'a str,
    },
    /// A directive, which paints a subtree of its own.
    Directive {
        source: Range<usize>,
        directive: DirectiveBlock<'a>,
    },
}

#[cfg(test)]
impl Piece<'_> {
    /// Whether the piece is a fenced code block.
    pub(in crate::ui) fn is_code(&self) -> bool {
        matches!(self, Self::Code { .. })
    }

    /// The characters this piece shows. A directive paints its own subtree, so it has no text of
    /// its own here.
    pub(in crate::ui) fn text(&self) -> &str {
        match self {
            Self::Prose { inline, .. } => &inline.text,
            Self::Code { body, .. } => body,
            Self::Directive { .. } => "",
        }
    }
}

/// Everything a block shows, in order: prose with its inline Markdown, fenced code verbatim, and
/// directives as themselves.
///
/// Fences are cut before the inline parser sees them: `render_inline` reads a single backtick as
/// an inline code span, so a template literal inside a fence would otherwise lose its backticks.
pub(in crate::ui) fn pieces(text: &str, palette: Palette) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    for (source, section) in content_sections(text).scan(0, |offset, section| {
        let start = *offset;
        *offset += match section {
            ContentSection::Text(text) => text.len(),
            ContentSection::Directive(directive) => directive.source.len(),
        };
        Some((start..*offset, section))
    }) {
        match section {
            ContentSection::Text(section) => {
                for segment in fence::segments(section) {
                    let at = source.start + segment.range().start;
                    let part = segment.text();
                    if part.trim().is_empty() {
                        continue;
                    }
                    // The line break that ends the piece is the line's terminator, not a blank
                    // line the reader wrote: prose lost it when the whole section was trimmed,
                    // and a fence's body carries the closing line's break.
                    let part = part.trim_end_matches(['\r', '\n']);
                    match segment {
                        Segment::Prose { .. } => pieces.push(Piece::Prose {
                            at,
                            inline: render_inline(part, palette),
                        }),
                        Segment::Code { .. } => pieces.push(Piece::Code { at, body: part }),
                    }
                }
            }
            ContentSection::Directive(directive) => {
                pieces.push(Piece::Directive { source, directive })
            }
        }
    }
    pieces
}

impl RenderOnce for BlockText {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            name,
            text,
            clamp_prose,
            locale,
            palette,
        } = self;
        div()
            .id(ElementId::Name(name.clone()))
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_4)
            .children(pieces(&text, palette).into_iter().filter_map(|piece| {
                match piece {
                    Piece::Prose { at, inline } => Some(
                        div()
                            .when(clamp_prose, |el| el.line_clamp(2))
                            .child(rich_inline(
                                ElementId::named_usize(format!("{name}-text"), at),
                                inline,
                            ))
                            .into_any_element(),
                    ),
                    Piece::Code { at, body } => Some(code_block(
                        ElementId::named_usize(format!("{name}-code"), at),
                        body,
                        clamp_prose,
                        palette,
                    )),
                    // A directive's body is rendered by a nested `BlockText`, so a fence
                    // inside it reaches this same split.
                    Piece::Directive { source, directive } => {
                        render_directive(directive, source, &name, locale, palette)
                    }
                }
            }))
    }
}

/// A fenced code block's body, painted as code.
///
/// The body is the text's own characters — backticks, `*`, and indentation are what the reader
/// wrote — on the surface inline code already uses, so a fence reads as code and not as prose
/// that lost its syntax.
fn code_block(id: ElementId, body: &str, clamp: bool, p: Palette) -> AnyElement {
    div()
        .id(id)
        .debug_selector(|| "block-code".into())
        .when(clamp, |el| el.line_clamp(2))
        .min_w_0()
        .px(Tokens::SPACE_8)
        .py(Tokens::SPACE_6)
        .rounded(Tokens::RADIUS_MD)
        .bg(rgb(mixed_color(p.canvas, p.ink, 0.06)))
        .text_color(rgb(p.ink))
        .font_family("monospace")
        .child(body.to_owned())
        .into_any_element()
}

/// The name a directive's inner block carries.
///
/// Its parent block, where the directive starts, and the role: two directives in one block differ
/// in the middle segment, and the same block in two places differs in the first.
fn directive_body_name(name: &str, start: usize) -> SharedString {
    format!("{name}-{start}-body").into()
}

fn render_directive(
    directive: DirectiveBlock<'_>,
    source: Range<usize>,
    name: &SharedString,
    locale: Locale,
    p: Palette,
) -> Option<AnyElement> {
    use DirectiveKind::*;

    let body = directive
        .body
        .strip_suffix("\r\n")
        .or_else(|| directive.body.strip_suffix('\n'))
        .unwrap_or(directive.body);
    let card = || {
        div()
            .px(Tokens::SPACE_12)
            .py(Tokens::SPACE_8)
            .rounded(Tokens::RADIUS_LG)
    };
    // A directive's own subtree is namespaced by the block it sits in and where it starts, so a
    // second directive in the same block cannot answer to the same element ids.
    let inner = directive_body_name(name, source.start);
    let markup = || BlockText {
        name: inner.clone(),
        text: body.to_owned(),
        clamp_prose: false,
        locale,
        palette: p,
    };
    let body = match directive.kind {
        Comment => return None,
        Quote => {
            let indigo = mixed_color(p.blue, 0x8b5cf6, 0.45);
            card()
                .debug_selector(|| "directive-quote".into())
                .bg(mix(p.canvas, indigo, 0.10))
                .text_color(mix(p.ink, indigo, 0.45))
                .flex()
                .items_start()
                .gap(Tokens::SPACE_6)
                .child(
                    div()
                        .w(px(16.))
                        .flex_shrink_0()
                        .text_size(px(28.))
                        .line_height(px(24.))
                        .text_color(mix(p.canvas, indigo, 0.65))
                        .child("“"),
                )
                .child(div().flex_1().min_w_0().child(markup()))
        }
        Note | Tip | Important | Caution | Warning | Pinned => {
            let (key, label, icon, color) = match directive.kind {
                Note => ("directive-note", "Note", "icons/file-text.svg", p.blue),
                Tip => ("directive-tip", "Tip", "icons/lightbulb.svg", p.blue),
                Important => (
                    "directive-important",
                    "Important",
                    "icons/circle-alert.svg",
                    p.red,
                ),
                Caution => ("directive-caution", "Caution", "icons/flame.svg", p.amber),
                Warning => (
                    "directive-warning",
                    "Warning",
                    "icons/triangle-alert.svg",
                    p.amber,
                ),
                Pinned => ("directive-pinned", "Pinned", "icons/pin.svg", p.blue),
                _ => unreachable!(),
            };
            card()
                .debug_selector(move || key.into())
                .bg(mix(p.canvas, color, 0.09))
                .text_color(rgb(p.ink))
                .flex()
                .flex_col()
                .gap(Tokens::SPACE_2)
                .child(
                    div()
                        .debug_selector(move || format!("directive-label-{label}"))
                        .flex()
                        .items_center()
                        .gap(Tokens::SPACE_6)
                        .text_size(Tokens::TEXT_BODY_MEDIUM)
                        .line_height(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(color))
                        .child(
                            Icon::empty()
                                .path(icon)
                                .size(Tokens::TEXT_DETAIL_SMALL)
                                .text_color(rgb(color)),
                        )
                        .child(label),
                )
                .child(markup())
        }
        Src | Example | Query | Export => {
            let label = match directive.kind {
                Src => directive
                    .options
                    .split_ascii_whitespace()
                    .next()
                    .map(str::to_owned),
                Query => Some(locale.text("directive-query")),
                Export => {
                    let format = directive.options.split_ascii_whitespace().next()?;
                    if !format.eq_ignore_ascii_case("html") && !format.eq_ignore_ascii_case("latex")
                    {
                        return None;
                    }
                    Some(locale.text("directive-export"))
                }
                _ => None,
            };
            let code = Palette::new(true);
            card()
                .debug_selector(|| "directive-literal".into())
                .bg(mix(code.panel, code.blue_tint, 0.35))
                .text_color(rgb(code.ink))
                .flex()
                .flex_col()
                .when_some(label, |el, label| {
                    el.child(
                        div()
                            .text_size(Tokens::TEXT_SMALL)
                            .text_color(rgb(code.muted))
                            .child(label),
                    )
                })
                .child(div().font_family("monospace").child(body.to_owned()))
        }
        Center | Custom => div()
            .when(directive.kind == Center, |el| el.text_center())
            .child(markup()),
    };
    Some(
        body.id(ElementId::named_usize(
            format!("{name}-directive"),
            source.start,
        ))
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives_in_one_block_get_different_names() {
        let first = directive_body_name("block", 0);
        let second = directive_body_name("block", 128);
        assert_ne!(
            first, second,
            "two directives in one block must not collide"
        );
        assert_ne!(
            directive_body_name("left", 0),
            directive_body_name("right", 0),
            "the same offset in two blocks must not collide"
        );
    }
}
