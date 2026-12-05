use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
};

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;

/// A key binding as the legend shows it.
#[derive(Clone)]
pub(in crate::ui) struct Shortcut {
    pub keys: &'static str,
    pub label: String,
}

/// A disclosure button over the shortcut legend.
#[derive(IntoElement)]
pub(super) struct ShortcutLegend {
    pub shortcuts: Vec<Shortcut>,
    pub expanded: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_toggle: EventHandler<()>,
}

impl RenderOnce for ShortcutLegend {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p) = (self.locale, self.palette);
        div()
            .debug_selector(|| "shortcuts".into())
            .pt_4()
            .border_t_1()
            .border_color(rgb(p.rail_line))
            .flex_shrink_0()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(
                Button::new("shortcuts-toggle")
                    .small()
                    .ghost()
                    .w_full()
                    .h(px(32.))
                    .text_color(rgb(p.muted))
                    .accessibility_label(lang.text("shortcuts"))
                    .child(
                        div()
                            .flex_1()
                            .text_left()
                            .text_xs()
                            .child(lang.text("shortcuts")),
                    )
                    .child(glyph(
                        if self.expanded {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        },
                        12.,
                        p.muted,
                    ))
                    .on_click(self.on_toggle.listener(())),
            )
            .when(self.expanded, |el| {
                el.children(self.shortcuts.into_iter().map(|Shortcut { keys, label }| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py(Tokens::SPACE_2)
                        .child(
                            div().min_w(px(34.)).child(
                                div()
                                    .px_1()
                                    .rounded(Tokens::RADIUS_SM)
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .bg(rgb(p.canvas))
                                    .font_family("monospace")
                                    .text_size(Tokens::TEXT_XSMALL)
                                    .child(keys),
                            ),
                        )
                        .child(label)
                }))
            })
    }
}
