use gpui::{App, InteractiveElement as _, IntoElement, RenderOnce, Window, prelude::*, px};
use gpui_component::{
    Disableable, Icon, Sizable,
    button::{Button, ButtonVariants},
};

use crate::{locale::Locale, ui::events::EventHandler};

/// A fold affordance; the caller decides whether its state is local or graph-backed.
#[derive(IntoElement)]
pub(super) struct FoldToggle {
    pub id: &'static str,
    pub expanded: bool,
    pub enabled: bool,
    /// The bullet head's chevron: a 12px slot, without the button's own padding.
    pub compact: bool,
    pub locale: Locale,
    pub on_change: EventHandler<bool>,
}

impl RenderOnce for FoldToggle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let label = self.locale.text(if self.expanded {
            "collapse-subtasks"
        } else {
            "expand-subtasks"
        });
        Button::new(self.id)
            .debug_selector(move || self.id.into())
            .ghost()
            .small()
            .when(self.compact, |button| {
                button.w(px(12.)).h(px(20.)).px(px(0.))
            })
            .disabled(!self.enabled)
            .icon(Icon::empty().path(if self.expanded {
                "icons/chevron-down.svg"
            } else {
                "icons/chevron-right.svg"
            }))
            .tooltip(label.clone())
            .accessibility_label(label)
            .on_click(self.on_change.stopping_listener(!self.expanded))
    }
}
