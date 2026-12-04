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
    /// The list row's leading dot, which keeps the affordance out of the title's way.
    pub dot: bool,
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
        if self.dot {
            button.w(px(14.)).h(px(20.)).px(px(0.)).child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(mix(p.canvas, p.faint, 0.55))
                    .hover(move |el| el.bg(rgb(p.muted))),
            )
        } else {
            button.icon(Icon::empty().path("icons/maximize-2.svg"))
        }
    }
}
