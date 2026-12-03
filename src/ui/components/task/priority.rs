use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::Priority;

use super::{TaskAction, menu::priority_menu};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, mixed_color};

/// The `#A` tag: the chip in a task row and the tag at the head of each priority menu row, so the
/// trigger and the menu it opens share one look. `None` is the "no priority" tag, tinted muted.
pub(super) fn priority_tag(
    priority: Option<Priority>,
    palette: Palette,
) -> impl IntoElement + use<> {
    let tone = priority.map_or(palette.muted, |priority| palette.priority(priority));
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .w(px(24.))
        .h(px(20.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(mixed_color(palette.canvas, tone, 0.32)))
        .bg(rgb(mixed_color(palette.canvas, tone, 0.1)))
        .text_size(px(10.5))
        .font_family("monospace")
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tone))
        .child(priority.map_or_else(
            || "–".to_owned(),
            |priority| format!("#{}", priority.as_str()),
        ))
}

/// The inline `#A` chip before a task title; it opens the priority menu.
#[derive(IntoElement)]
pub(super) struct PriorityChip {
    pub priority: Priority,
    pub enabled: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl RenderOnce for PriorityChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        priority_menu(
            Some(self.priority),
            Button::new("row-priority")
                .ghost()
                .mt(px(2.))
                .h(px(20.))
                .w(px(24.))
                .px(px(0.))
                .child(priority_tag(Some(self.priority), self.palette))
                .accessibility_label(format!("#{}", self.priority.as_str()))
                .disabled(!self.enabled),
            self.locale,
            &self.on_change,
        )
    }
}
