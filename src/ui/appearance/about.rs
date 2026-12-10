//! The About page: what this build is, which graph it has open, and where its history lives.
//!
//! It is the first item of the app menu on macOS. Like the other pages it replaces the content
//! instead of opening a window, and Escape leaves it.

use super::super::TodoApp;
use crate::ui::theme::{Palette, Tokens};
use crate::update::VERSION;
use gpui::{Context, Div, FontWeight, div, img, prelude::*, px, rgb};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
};

impl TodoApp {
    pub(super) fn about_page(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lang = self.locale;
        let graph = self
            .root
            .as_deref()
            .map(super::home_path)
            .unwrap_or_else(|| lang.text("settings-graph-none"));

        let row = |label: String, control: Div| {
            div()
                .flex()
                .items_center()
                .gap_4()
                .min_h(px(44.))
                .px_3()
                .py(px(5.))
                .border_t_1()
                .border_color(rgb(p.line))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(Tokens::TEXT_BODY_MEDIUM)
                        .text_color(rgb(p.ink))
                        .child(label),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(control),
                )
        };

        div()
            .id("about-page")
            .debug_selector(|| "about-page".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .child(
                div().flex_shrink_0().child(
                    div().flex().items_center().h(px(52.)).px_5().child(
                        Button::new("about-back")
                            .debug_selector(|| "about-back".into())
                            .small()
                            .ghost()
                            .icon(gpui_component::Icon::empty().path("icons/chevron-left.svg"))
                            .label(lang.text("back-to-list"))
                            .accessibility_label(lang.text("back-to-list"))
                            .on_click(
                                cx.listener(|app, _, window, cx| app.close_surface(window, cx)),
                            ),
                    ),
                ),
            )
            .child(
                div().flex_shrink_0().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(Tokens::LIST_COLUMN_WIDTH)
                        .px_6()
                        .pt_3()
                        .pb_3()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .text_color(rgb(p.ink))
                        .child(
                            div()
                                .text_size(Tokens::TEXT_VIEW_HEADING)
                                .font_weight(FontWeight::BOLD)
                                .child(lang.text("about-title")),
                        )
                        .child(
                            div()
                                .text_size(Tokens::TEXT_BODY_MEDIUM)
                                .text_color(rgb(p.muted))
                                .child(lang.variable(
                                    "about-version",
                                    "version",
                                    VERSION.to_owned(),
                                )),
                        ),
                ),
            )
            .child(
                div()
                    .id("about-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(Tokens::LIST_COLUMN_WIDTH)
                                .px_6()
                                .pt_6()
                                .pb_6()
                                .flex()
                                .flex_col()
                                .gap(px(18.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_1()
                                        .child(img(crate::BRAND_ICON).size(px(56.)))
                                        .child(
                                            div()
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::BOLD)
                                                .child(lang.text("app-name")),
                                        )
                                        .child(
                                            div()
                                                .text_size(Tokens::TEXT_SMALL)
                                                .text_color(rgb(p.muted))
                                                .child(lang.variable(
                                                    "about-version",
                                                    "version",
                                                    VERSION.to_owned(),
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .border_1()
                                        .border_color(rgb(p.line))
                                        .rounded(Tokens::RADIUS_LG)
                                        .child(row(
                                            lang.text("about-graph"),
                                            div()
                                                .max_w(px(360.))
                                                .min_w_0()
                                                .truncate()
                                                .text_size(Tokens::TEXT_BODY_MEDIUM)
                                                .text_color(rgb(p.ink))
                                                .child(graph),
                                        ))
                                        .child(row(
                                            lang.text("release-notes"),
                                            div().child(
                                                Button::new("about-release-notes")
                                                    .debug_selector(|| "about-release-notes".into())
                                                    .small()
                                                    .ghost()
                                                    .text_color(rgb(p.blue))
                                                    .label(lang.text("release-notes-history"))
                                                    .on_click(cx.listener(|app, _, window, cx| {
                                                        app.open_release_notes(window, cx);
                                                    })),
                                            ),
                                        )),
                                ),
                        ),
                    ),
            )
    }
}
