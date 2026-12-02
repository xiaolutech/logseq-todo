use gpui::{Svg, prelude::*, px, rgb, svg};
use gpui_component::{Sizable, button::Button};

use crate::ui::theme::Palette;

pub(in crate::ui) fn glyph(path: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

pub(in crate::ui) fn button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    p: Palette,
) -> Button {
    Button::new(id)
        .small()
        .outline()
        .text_color(rgb(p.muted))
        .label(label)
}

pub(in crate::ui) fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}
