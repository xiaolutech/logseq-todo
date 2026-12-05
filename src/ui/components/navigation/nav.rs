use gpui::{App, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use logseq_todo::tasks::View;

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens, mixed_color};
use crate::ui::widgets::glyph;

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
            View::Today => (Some("icons/sun.svg"), p.muted),
            View::Overdue => (Some("icons/circle-alert.svg"), p.red),
            View::Upcoming => (Some("icons/calendar.svg"), p.muted),
            View::Anytime => (Some("icons/inbox.svg"), p.muted),
            View::Someday => (Some("icons/archive.svg"), p.muted),
            View::Calendar => (Some("icons/calendar.svg"), p.muted),
            View::Status(marker) => (None, p.status(marker)),
        };
        div()
            .id(view.label())
            .debug_selector(|| view.label().into())
            .h(px(28.))
            .flex()
            .items_center()
            .gap(Tokens::SPACE_8)
            .px(Tokens::SPACE_10)
            .text_size(Tokens::TEXT_BODY_MEDIUM)
            .rounded(Tokens::RADIUS_MD)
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
                        Some(path) => {
                            glyph(path, 16., if selected { p.rail_selected_ink } else { tone })
                                .into_any_element()
                        }
                        None => div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb(if selected { p.rail_selected_ink } else { tone }))
                            .into_any_element(),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .when(matches!(view, View::Status(_)), |el| {
                        el.text_size(Tokens::TEXT_BODY)
                    })
                    .child(self.locale.view(view)),
            )
            .when_some(count, |el, count| {
                el.child(
                    div()
                        .min_w(px(16.))
                        .text_right()
                        .text_size(Tokens::TEXT_BODY)
                        .text_color(rgb(if selected {
                            p.rail_selected_ink
                        } else if view == View::Overdue {
                            p.red
                        } else {
                            p.muted
                        }))
                        .child(count.to_string()),
                )
            })
    }
}
