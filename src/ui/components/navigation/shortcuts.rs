use gpui::{Anchor, App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    popover::Popover,
};

use crate::locale::Locale;
use crate::ui::theme::{Palette, Tokens};

/// A key binding as the legend shows it.
#[derive(Clone)]
pub(in crate::ui) struct Shortcut {
    pub keys: &'static str,
    pub label: String,
}

/// The shortcut legend shown over the rail.
#[derive(IntoElement)]
pub(super) struct ShortcutLegend {
    pub shortcuts: Vec<Shortcut>,
    pub locale: Locale,
    pub palette: Palette,
}

impl RenderOnce for ShortcutLegend {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (lang, p) = (self.locale, self.palette);
        let title = lang.text("shortcuts");
        Popover::new("shortcuts")
            .anchor(Anchor::BottomRight)
            .trigger(
                Button::new("shortcuts-toggle")
                    .debug_selector(|| "shortcuts-toggle".into())
                    .small()
                    .ghost()
                    .size(px(28.))
                    .label(lang.text("shortcuts-button"))
                    .accessibility_label(title.clone())
                    .tooltip(title.clone()),
            )
            .child(
                div()
                    .id("shortcuts-overlay")
                    .debug_selector(|| "shortcuts-overlay".into())
                    .w(px(196.))
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(
                        div()
                            .mb_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink))
                            .child(title),
                    )
                    .children(self.shortcuts.into_iter().map(|Shortcut { keys, label }| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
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
                    })),
            )
    }
}
