use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, prelude::*, px, rgb};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::Priority;

use super::{TaskAction, menu::priority_menu};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, mixed_color};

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
        let p = self.palette;
        let color = p.priority(self.priority);
        priority_menu(
            Some(self.priority),
            Button::new("row-priority")
                .ghost()
                .mt(px(2.))
                .h(px(20.))
                .w(px(24.))
                .px(px(0.))
                .rounded(px(4.))
                .border_color(rgb(mixed_color(p.canvas, color, 0.32)))
                .text_size(px(10.5))
                .font_family("monospace")
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .label(format!("#{}", self.priority.as_str()))
                .disabled(!self.enabled),
            self.locale,
            &self.on_change,
        )
    }
}
