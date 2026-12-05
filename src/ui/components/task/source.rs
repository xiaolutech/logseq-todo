use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, rgb};

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// A quiet source breadcrumb that opens the original block in Logseq.
#[derive(IntoElement)]
pub(super) struct TaskSource {
    pub view: String,
    pub page: String,
    pub ancestors: Vec<String>,
    pub locale: Locale,
    pub palette: Palette,
    pub on_open: EventHandler<()>,
}

impl RenderOnce for TaskSource {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let breadcrumb = std::iter::once(self.page)
            .chain(self.ancestors.into_iter().map(|text| {
                if text.is_empty() {
                    self.locale.text("untitled-block")
                } else {
                    text
                }
            }))
            .collect::<Vec<_>>()
            .join(" / ");
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap_2()
            .text_size(Tokens::TEXT_BODY)
            .text_color(rgb(p.muted))
            .child(self.view)
            .child(div().text_color(rgb(p.faint)).child("›"))
            .child(
                div()
                    .id("task-source")
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .hover(move |el| el.text_color(rgb(p.link)))
                    .on_click(self.on_open.listener(()))
                    .child(breadcrumb),
            )
    }
}
