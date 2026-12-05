use gpui::{App, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};

use crate::{
    locale::Locale,
    ui::{
        events::EventHandler,
        theme::{Palette, mix},
    },
};

/// A consistent, keyboard-accessible entry into a task's Zoom page.
#[derive(IntoElement)]
pub(super) struct OpenTask {
    pub locale: Locale,
    pub palette: Palette,
    /// The bullet head's `⋯`, which stays out of the way until the pointer is over the row.
    pub dots: bool,
    pub on_open: EventHandler<()>,
}

impl RenderOnce for OpenTask {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let label = self.locale.text("open-task");
        let p = self.palette;
        let button = Button::new("open-task")
            .debug_selector(|| "open-task".into())
            .ghost()
            .small()
            .text_color(rgb(p.muted))
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(self.on_open.stopping_listener(()));
        if self.dots {
            let dot = || {
                div()
                    .size(px(2.5))
                    .rounded_full()
                    .bg(mix(p.canvas, p.muted, 0.72))
            };
            button.w(px(14.)).h(px(20.)).px(px(0.)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(dot())
                    .child(dot())
                    .child(dot()),
            )
        } else {
            button.icon(Icon::empty().path("icons/maximize-2.svg"))
        }
    }
}
