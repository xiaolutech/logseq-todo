use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, rgb};
use logseq_graph::document::{extract_page_refs, extract_tags};

use crate::locale::Locale;
use crate::ui::appearance::theme::Palette;
use crate::ui::appearance::widgets::{button, glyph};
use crate::ui::events::EventHandler;

/// Where a task lives in the graph: page and parent breadcrumb, block number, the pages and tags
/// it mentions, and a button that opens the block in Logseq.
#[derive(IntoElement)]
pub(super) struct TaskSource {
    pub page: String,
    pub ancestors: Vec<String>,
    pub block_position: u64,
    pub title: String,
    pub locale: Locale,
    pub palette: Palette,
    pub on_open: EventHandler<()>,
}

impl RenderOnce for TaskSource {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p) = (self.locale, self.palette);
        let breadcrumb = std::iter::once(self.page)
            .chain(self.ancestors)
            .collect::<Vec<_>>()
            .join(" › ");
        let tags = extract_tags(&self.title)
            .into_iter()
            .map(|tag| format!("#{tag}"));
        let refs = extract_page_refs(&self.title)
            .into_iter()
            .map(|target| format!("[[{target}]]"));
        let mentions = tags.chain(refs).collect::<Vec<_>>().join("  ");
        div()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(glyph("icons/file-text.svg", 14., p.muted))
                    .child(lang.text("source")),
            )
            .child(div().text_sm().text_color(rgb(p.link)).child(breadcrumb))
            .child(lang.count("block-number", self.block_position as usize))
            .when(!mentions.is_empty(), |el| {
                el.child(div().text_color(rgb(p.blue)).child(mentions))
            })
            .child(
                button("open-in-logseq", lang.text("open-in-logseq"), p)
                    .mt_2()
                    .self_start()
                    .on_click(self.on_open.listener(())),
            )
    }
}
