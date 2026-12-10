use gpui::{App, Entity, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable,
    input::{Input, InputState},
};

use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;

#[derive(IntoElement)]
pub(in crate::ui) struct SearchBar {
    pub input: Entity<InputState>,
    pub palette: Palette,
    /// The view the query filters, named while the query is set. The placeholder is what says so
    /// when the field is empty, and it is not painted once there is text.
    pub scope: Option<SharedString>,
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
                        .prefix(
                            div()
                                .flex()
                                .items_center()
                                .gap(Tokens::SPACE_4)
                                .child(glyph("icons/search.svg", 14., p.muted))
                                // The selector carries the words because the label is the only
                                // paint of the scope, so a test has nothing else to read.
                                .when_some(self.scope, |prefix, scope| {
                                    let selector = scope.clone();
                                    prefix.child(
                                        div()
                                            .debug_selector(move || {
                                                format!("search-scope-{selector}")
                                            })
                                            .text_size(Tokens::TEXT_BODY)
                                            .text_color(rgb(p.muted))
                                            .child(scope),
                                    )
                                }),
                        )
                        .cleanable(true),
                ),
        )
    }
}
