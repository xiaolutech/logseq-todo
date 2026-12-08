use gpui::{
    AnyElement, App, ElementId, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, rgb,
};
use gpui_component::Icon;
use logseq_graph::document::{ContentSection, DirectiveBlock, DirectiveKind, content_sections};

use super::title::rich_text;
use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens};

#[derive(IntoElement)]
pub(super) struct BlockText {
    pub id: ElementId,
    pub text: String,
    pub clamp_prose: bool,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for BlockText {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            id,
            text,
            clamp_prose,
            locale,
            palette,
        } = self;
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(Tokens::SPACE_4)
            .children(
                content_sections(&text)
                    .enumerate()
                    .filter_map(|(index, section)| {
                        let id = ElementId::named_usize("text", index);
                        match section {
                            ContentSection::Text(text) if !text.trim().is_empty() => Some(
                                div()
                                    .when(clamp_prose, |el| el.line_clamp(2))
                                    .child(rich_text(
                                        id,
                                        text.trim_end_matches(['\r', '\n']).to_owned(),
                                        palette,
                                    ))
                                    .into_any_element(),
                            ),
                            ContentSection::Text(_) => None,
                            ContentSection::Directive(directive) => {
                                render_directive(id, directive, locale, palette)
                            }
                        }
                    }),
            )
    }
}

fn render_directive(
    id: ElementId,
    directive: DirectiveBlock<'_>,
    locale: Locale,
    p: Palette,
) -> Option<AnyElement> {
    use DirectiveKind::*;

    let body = directive
        .body
        .strip_suffix("\r\n")
        .or_else(|| directive.body.strip_suffix('\n'))
        .unwrap_or(directive.body);
    let panel = || {
        div()
            .px(Tokens::SPACE_12)
            .py(Tokens::SPACE_6)
            .rounded(Tokens::RADIUS_SM)
            .bg(rgb(p.panel))
    };
    let markup = || BlockText {
        id,
        text: body.to_owned(),
        clamp_prose: false,
        locale,
        palette: p,
    };
    let body = match directive.kind {
        Comment => return None,
        Quote => panel()
            .debug_selector(|| "directive-quote".into())
            .border_l_2()
            .border_color(rgb(p.blue))
            .child(markup()),
        Note | Tip | Important | Caution | Warning | Pinned => {
            let (key, icon, color) = match directive.kind {
                Note => ("directive-note", "icons/file-text.svg", p.ink),
                Tip => ("directive-tip", "icons/lightbulb.svg", p.ink),
                Important => ("directive-important", "icons/circle-alert.svg", p.red),
                Caution => ("directive-caution", "icons/flame.svg", p.amber),
                Warning => ("directive-warning", "icons/triangle-alert.svg", p.amber),
                Pinned => ("directive-pinned", "icons/pin.svg", p.ink),
                _ => unreachable!(),
            };
            panel()
                .debug_selector(move || key.into())
                .flex()
                .items_start()
                .gap(Tokens::SPACE_8)
                .child(
                    Icon::empty()
                        .path(icon)
                        .size(Tokens::TEXT_DETAIL_SMALL)
                        .text_color(rgb(color)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(color))
                                .child(locale.text(key)),
                        )
                        .child(markup()),
                )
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
            panel()
                .debug_selector(|| "directive-literal".into())
                .flex()
                .flex_col()
                .when_some(label, |el, label| {
                    el.child(div().text_xs().text_color(rgb(p.muted)).child(label))
                })
                .child(div().font_family("monospace").child(body.to_owned()))
        }
        Center | Custom => div()
            .when(directive.kind == Center, |el| el.text_center())
            .child(markup()),
    };
    Some(body.into_any_element())
}
