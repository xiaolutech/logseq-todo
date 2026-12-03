use gpui::{App, IntoElement, RenderOnce, Window, prelude::*, rgb};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};

use crate::{
    locale::Locale,
    ui::{events::EventHandler, theme::Palette},
};

/// A consistent, keyboard-accessible entry into a task's Zoom page.
#[derive(IntoElement)]
pub(super) struct OpenTask {
    pub locale: Locale,
    pub palette: Palette,
    pub on_open: EventHandler<()>,
}

impl RenderOnce for OpenTask {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let label = self.locale.text("open-task");
        Button::new("open-task")
            .debug_selector(|| "open-task".into())
            .ghost()
            .small()
            .icon(Icon::empty().path("icons/maximize-2.svg"))
            .text_color(rgb(self.palette.muted))
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(self.on_open.stopping_listener(()))
    }
}
