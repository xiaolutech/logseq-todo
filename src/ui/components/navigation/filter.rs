use gpui::{App, Entity, IntoElement, RenderOnce, Window, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::Tag;

use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

/// The search field beside the tag filter. The caller owns the search input entity.
#[derive(IntoElement)]
pub(in crate::ui) struct FilterBar {
    pub input: Entity<InputState>,
    pub selected: Option<Tag>,
    pub tags: Vec<Tag>,
    pub compact: bool,
    pub dark: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_tag: EventHandler<Option<Tag>>,
    pub on_theme: EventHandler<()>,
}

impl RenderOnce for FilterBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let dark = self.dark;
        let theme_label = self
            .locale
            .text(if dark { "theme-light" } else { "theme-dark" });
        let theme = Button::new("toolbar-theme")
            .debug_selector(|| "toolbar-theme".into())
            .small()
            .ghost()
            .h_6()
            .w_6()
            .icon(Icon::empty().path(if dark {
                "icons/sun.svg"
            } else {
                "icons/moon.svg"
            }))
            .accessibility_label(theme_label.clone())
            .tooltip(theme_label)
            .on_click(self.on_theme.listener(()));
        div()
            .w_full()
            .when(!self.compact, |el| {
                el.mt_5().pb_5().border_b_1().border_color(rgb(p.line))
            })
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| "toolbar-search".into())
                    .flex_1()
                    .min_w_0()
                    .max_w(px(320.))
                    .child(
                        Input::new(&self.input)
                            .small()
                            .prefix(glyph("icons/search.svg", 14., p.muted))
                            .cleanable(true),
                    ),
            )
            .child(TagFilter {
                selected: self.selected,
                tags: self.tags,
                locale: self.locale,
                on_select: self.on_tag,
            })
            .child(theme)
    }
}

/// A tag dropdown with "all tags" first, and a clear button while a tag is selected.
#[derive(IntoElement)]
struct TagFilter {
    selected: Option<Tag>,
    tags: Vec<Tag>,
    locale: Locale,
    on_select: EventHandler<Option<Tag>>,
}

impl RenderOnce for TagFilter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let lang = self.locale;
        let label = move |tag: Option<&Tag>| {
            tag.map_or_else(|| lang.text("all-tags"), |tag| format!("#{}", tag.name))
        };
        let selected_key = self.selected.as_ref().map(|tag| tag.key.clone());
        let (tags, on_select) = (self.tags, self.on_select.clone());
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("tag-filter")
                    .debug_selector(|| "toolbar-tag".into())
                    .small()
                    .h_6()
                    .outline()
                    .max_w(px(160.))
                    .child(div().truncate().child(label(self.selected.as_ref())))
                    .child("▾")
                    .dropdown_menu(move |menu, _, _| {
                        std::iter::once(None)
                            .chain(tags.iter().cloned().map(Some))
                            .fold(menu.scrollable(true), |menu, tag| {
                                let checked =
                                    tag.as_ref().map(|tag| &tag.key) == selected_key.as_ref();
                                menu.item(
                                    PopupMenuItem::new(label(tag.as_ref()))
                                        .checked(checked)
                                        .on_click(on_select.listener(tag)),
                                )
                            })
                    }),
            )
            .when(self.selected.is_some(), |el| {
                let label = lang.text("clear-tag-filter");
                el.child(
                    div().debug_selector(|| "clear-tag-filter".into()).child(
                        Button::new("clear-tag-filter")
                            .small()
                            .h_6()
                            .outline()
                            .icon(Icon::empty().path("icons/close.svg"))
                            .accessibility_label(label.clone())
                            .tooltip(label)
                            .on_click(self.on_select.listener(None)),
                    ),
                )
            })
    }
}
