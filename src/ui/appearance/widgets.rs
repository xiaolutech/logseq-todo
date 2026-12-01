use gpui::{Div, Stateful, Svg, div, prelude::*, px, rgb, svg};

use super::theme::Palette;

pub(super) fn glyph(path: &'static str, size: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}

pub(super) fn button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .rounded_md()
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.panel))
        .px_2()
        .py(px(4.))
        .text_xs()
        .text_color(rgb(p.muted))
        .cursor_pointer()
        .hover(move |el| el.bg(rgb(p.hover)))
        .child(label.into())
}

pub(super) fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}
