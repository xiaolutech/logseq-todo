use super::actions::{ViewAction, ViewActions};
use super::theme::Palette;
use super::widgets::glyph;
use crate::locale::Locale;
use gpui::{App, Div, Entity, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, Sizable,
    button::Button,
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::Tag;

#[derive(IntoElement)]
pub(super) struct FilterBar {
    pub input: Entity<InputState>,
    pub selected: Option<Tag>,
    pub tags: Vec<Tag>,
    pub compact: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub actions: ViewActions,
}
impl RenderOnce for FilterBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.render_view()
    }
}
impl FilterBar {
    fn render_view(&self) -> Div {
        let (compact, p) = (self.compact, self.palette);
        let lang = self.locale;
        let selected = self.selected.as_ref();
        let label = selected.map_or_else(|| lang.text("all-tags"), |tag| format!("#{}", tag.name));
        let selected_key = selected.map(|tag| tag.key.clone());
        let tags = self.tags.clone();
        let actions = self.actions.clone();
        div()
            .when(!compact, |el| {
                el.mt_5().pb_5().border_b_1().border_color(rgb(p.line))
            })
            .flex()
            .items_center()
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .small()
                        .prefix(glyph("icons/search.svg", 14., p.muted))
                        .cleanable(true),
                ),
            )
            .child(
                Button::new("tag-filter")
                    .small()
                    .outline()
                    .max_w(px(160.))
                    .child(div().truncate().child(label))
                    .child("▾")
                    .dropdown_menu(move |menu, _, _| {
                        std::iter::once(None)
                            .chain(tags.iter().cloned().map(Some))
                            .fold(menu.scrollable(true), |menu, tag| {
                                let checked =
                                    tag.as_ref().map(|tag| &tag.key) == selected_key.as_ref();
                                let label = tag.as_ref().map_or_else(
                                    || lang.text("all-tags"),
                                    |tag| format!("#{}", tag.name),
                                );
                                menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(checked)
                                        .on_click(actions.listener(ViewAction::SetTag(tag))),
                                )
                            })
                    }),
            )
            .when(selected.is_some(), |el| {
                let label = lang.text("clear-tag-filter");
                el.child(
                    div().debug_selector(|| "clear-tag-filter".into()).child(
                        Button::new("clear-tag-filter")
                            .small()
                            .outline()
                            .icon(Icon::empty().path("icons/close.svg"))
                            .accessibility_label(label.clone())
                            .tooltip(label)
                            .on_click(self.actions.listener(ViewAction::SetTag(None))),
                    ),
                )
            })
    }
}
