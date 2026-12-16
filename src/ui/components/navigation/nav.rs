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
    pub overdue: usize,
    pub selected: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_select: EventHandler<View>,
}

impl RenderOnce for NavItem {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, selected) = (self.palette, self.selected);
        let NavEntry { view, count } = self.entry;
        let icon = match view {
            View::Today => "icons/sun.svg",
            View::Waiting => "icons/clock.svg",
            View::Upcoming => "icons/calendar.svg",
            View::Anytime => "icons/inbox.svg",
            View::Someday => "icons/archive.svg",
            View::Completed => "icons/check.svg",
            _ => unreachable!("not a sidebar view"),
        };
        div()
            .id(view.label())
            .debug_selector(|| view.label().into())
            .h(px(28.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(Tokens::SPACE_8)
            .px(Tokens::SPACE_10)
            .text_size(Tokens::TEXT_BODY_MEDIUM)
            .rounded(Tokens::RADIUS_MD)
            .when(selected, |el| {
                el.bg(rgb(p.selected))
                    .text_color(rgb(p.blue_ink))
                    .font_weight(FontWeight::MEDIUM)
            })
            .hover(move |el| {
                el.bg(rgb(if selected {
                    p.selected
                } else {
                    mixed_color(p.rail, p.ink, 0.06)
                }))
            })
            .cursor_pointer()
            .on_click(self.on_select.listener(view))
            .child(glyph(
                icon,
                16.,
                if selected { p.blue_ink } else { p.muted },
            ))
            .child(div().flex_1().child(self.locale.view(view)))
            .when(self.overdue > 0, |el| {
                el.child(
                    div()
                        .debug_selector(|| "overdue-badge".into())
                        .rounded_full()
                        .px(Tokens::SPACE_6)
                        .bg(rgb(mixed_color(p.rail, p.red, 0.10)))
                        .text_color(rgb(p.red))
                        .text_size(Tokens::TEXT_SMALL)
                        .child(self.locale.count("overdue-badge", self.overdue)),
                )
            })
            .when_some(count.filter(|&count| count > 0), |el, count| {
                el.child(
                    div()
                        .debug_selector(move || format!("{}-count", view.label()))
                        .min_w(px(16.))
                        .text_right()
                        .text_size(Tokens::TEXT_BODY)
                        .text_color(rgb(p.muted))
                        .child(count.to_string()),
                )
            })
    }
}
