use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::Priority;

use super::{TaskAction, menu::priority_menu};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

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
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tone))
        .child(priority.map_or_else(
            || "–".to_owned(),
            |priority| format!("#{}", priority.as_str()),
        ))
}

/// The row's priority marker: a coloured flag and its letter, at the head of the title line.
pub(super) fn priority_flag(priority: Priority, palette: Palette) -> impl IntoElement + use<> {
    let tone = palette.priority(priority);
    div()
        .flex()
        .items_center()
        .justify_start()
        .flex_shrink_0()
        .gap(px(2.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tone))
        .child(glyph("icons/flag.svg", 10., tone))
        .child(priority.as_str())
}

/// The flag that leads a task's title; it opens the priority menu.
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
                .debug_selector(|| "task-priority".into())
                .ghost()
                .mt(px(4.))
                .h(px(20.))
                .w(px(24.))
                .px(px(0.))
                .child(priority_flag(self.priority, self.palette))
                .accessibility_label(format!("#{}", self.priority.as_str()))
                .disabled(!self.enabled),
            self.locale,
            &self.on_change,
        )
    }
}
