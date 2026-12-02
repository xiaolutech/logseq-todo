use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_todo::tasks::View;

use crate::locale::Locale;
use crate::ui::appearance::theme::{Palette, mixed_color};
use crate::ui::appearance::widgets::glyph;
use crate::ui::events::EventHandler;

/// One navigable view and its task count; views without a count show none.
#[derive(Clone, Copy)]
pub(in crate::ui) struct NavEntry {
    pub view: View,
    pub count: Option<usize>,
}

#[derive(IntoElement)]
pub(super) struct NavItem {
    pub entry: NavEntry,
    pub selected: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_select: EventHandler<View>,
}

impl RenderOnce for NavItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, selected) = (self.palette, self.selected);
        let NavEntry { view, count } = self.entry;
        let (icon, tone) = match view {
            View::Today => (Some("icons/sunrise.svg"), p.blue),
            View::Overdue => (Some("icons/circle-alert.svg"), p.red),
            View::Upcoming => (Some("icons/calendar.svg"), p.priority_c),
            View::Anytime => (Some("icons/inbox.svg"), p.muted),
            View::Someday => (Some("icons/archive.svg"), p.muted),
            View::Calendar => (Some("icons/calendar.svg"), p.blue),
            View::Status(marker) => (None, p.status(marker)),
        };
        div()
            .id(view.label())
            .debug_selector(|| view.label().into())
            .h(px(36.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .mb(px(3.))
            .rounded(px(6.))
            .when(selected, |el| {
                el.bg(rgb(p.rail_selected))
                    .text_color(rgb(p.rail_selected_ink))
                    .font_weight(FontWeight::MEDIUM)
            })
            .hover(move |el| {
                el.bg(rgb(if selected {
                    p.rail_selected
                } else {
                    mixed_color(p.rail, p.rail_selected, 0.6)
                }))
            })
            .cursor_pointer()
            .on_click(self.on_select.listener(view))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match icon {
                        Some(path) => glyph(path, 16., if selected { p.blue } else { tone })
                            .into_any_element(),
                        None => div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb(tone))
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .when(matches!(view, View::Status(_)), |el| {
                        el.font_family("monospace").text_size(px(12.5))
                    })
                    .child(self.locale.view(view)),
            )
            .when_some(count, |el, count| {
                el.child(
                    div()
                        .min_w(px(22.))
                        .text_center()
                        .rounded(px(5.))
                        .when(selected, |el| el.bg(rgb(p.canvas)))
                        .text_size(px(11.))
                        .text_color(rgb(if selected { p.blue_ink } else { p.muted }))
                        .child(count.to_string()),
                )
            })
    }
}
