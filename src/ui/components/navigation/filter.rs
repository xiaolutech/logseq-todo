use gpui::{
    App, Entity, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::{
    Sizable,
    input::{Input, InputState},
};

use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::{button, glyph};

#[derive(IntoElement)]
pub(in crate::ui) struct SearchBar {
    pub input: Entity<InputState>,
    pub palette: Palette,
    /// The view the query filters, named while the query is set. The placeholder is what says so
    /// when the field is empty, and it is not painted once there is text.
    pub scope: Option<SharedString>,
    /// The clear control and its label, shown exactly while the query is set.
    pub clear: Option<(SharedString, EventHandler<()>)>,
}

impl RenderOnce for SearchBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            input,
            palette: p,
            scope,
            clear,
        } = self;
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| "toolbar-search".into())
                    .flex_1()
                    .min_w_0()
                    .max_w(px(320.))
                    .child(
                        Input::new(&input)
                            .small()
                            .prefix(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(Tokens::SPACE_4)
                                    .child(glyph("icons/search.svg", 14., p.muted))
                                    // The selector carries the words because the label is the only
                                    // paint of the scope, so a test has nothing else to read.
                                    .when_some(scope, |prefix, scope| {
                                        let selector = scope.clone();
                                        prefix.child(
                                            div()
                                                .debug_selector(move || {
                                                    format!("search-scope-{selector}")
                                                })
                                                .px_1()
                                                .rounded(Tokens::RADIUS_SM)
                                                .bg(rgb(p.blue_tint))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_size(Tokens::TEXT_BODY)
                                                .text_color(rgb(p.blue))
                                                .child(scope),
                                        )
                                    }),
                            )
                            .cleanable(true),
                    ),
            )
            .when_some(clear, |el, (label, on_clear)| {
                el.child(
                    button("search-clear", label, p)
                        .debug_selector(|| "search-clear".into())
                        .text_color(rgb(p.blue))
                        .on_click(on_clear.listener(())),
                )
            })
    }
}
