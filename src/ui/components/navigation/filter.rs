use gpui::{App, Entity, IntoElement, RenderOnce, Window, div, prelude::*, px};
use gpui_component::{
    Sizable,
    input::{Input, InputState},
};

use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

#[derive(IntoElement)]
pub(in crate::ui) struct SearchBar {
    pub input: Entity<InputState>,
    pub palette: Palette,
}

impl RenderOnce for SearchBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        div().w_full().flex().items_center().justify_end().child(
            div()
                .debug_selector(|| "toolbar-search".into())
                .flex_1()
                .min_w_0()
                .max_w(px(320.))
                .child(
                    Input::new(&self.input)
                        .small()
                        .prefix(glyph("icons/search.svg", 14., p.muted))
                        .cleanable(true),
                ),
        )
    }
}
