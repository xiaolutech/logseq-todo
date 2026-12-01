use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::{Task, View};

use super::super::{Group, TodoApp};
use super::theme::{Palette, mixed_color};
use super::widgets::glyph;
use crate::locale::Locale;

impl TodoApp {
    pub(super) fn nav(
        &self,
        view: View,
        count: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.view == view;
        let (icon, tone) = match view {
            View::Today => (Some("icons/sunrise.svg"), p.blue),
            View::Overdue => (Some("icons/circle-alert.svg"), p.red),
            View::Upcoming => (Some("icons/calendar.svg"), p.priority_c),
            View::Anytime => (Some("icons/inbox.svg"), p.muted),
            View::Someday => (Some("icons/archive.svg"), p.muted),
            View::Status(marker) => (None, p.status(marker)),
        };
        div()
            .id(view.label())
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .mb(px(2.))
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
            .on_click(cx.listener(move |app, _, window, cx| app.switch_view(view, window, cx)))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match icon {
                        Some(path) => glyph(path, 16., tone).into_any_element(),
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
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(count.to_string()),
            )
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let dark = self.dark;
        let compact = self.compact;
        let has_graph = self.store.is_some();
        let this = cx.weak_entity();
        Button::new("settings")
            .small()
            .ghost()
            .label("⚙")
            .tooltip(lang.text("settings"))
            .dropdown_menu(move |menu, window, cx| {
                let theme_app = this.clone();
                let language_app = this.clone();
                let density_app = this.clone();
                let menu = menu
                    .submenu(lang.text("density"), window, cx, move |menu, _, _| {
                        [(false, "comfortable"), (true, "compact")]
                            .into_iter()
                            .fold(menu, |menu, (value, label)| {
                                let app = density_app.clone();
                                menu.item(
                                    PopupMenuItem::new(lang.text(label))
                                        .checked(compact == value)
                                        .on_click(move |_, _, cx| {
                                            app.update(cx, |app, cx| {
                                                if app.compact != value {
                                                    app.toggle_density(cx);
                                                }
                                            })
                                            .ok();
                                        }),
                                )
                            })
                    })
                    .submenu(lang.text("language"), window, cx, move |menu, _, _| {
                        Locale::available().fold(menu, |menu, locale| {
                            let app = language_app.clone();
                            menu.item(
                                PopupMenuItem::new(locale.text("language-name"))
                                    .checked(locale == lang)
                                    .on_click(move |_, window, cx| {
                                        app.update(cx, |app, cx| {
                                            app.switch_language(locale, window, cx)
                                        })
                                        .ok();
                                    }),
                            )
                        })
                    })
                    .submenu(
                        lang.text("theme"),
                        window,
                        cx,
                        move |menu: gpui_component::menu::PopupMenu, _, _| {
                            [(false, "light"), (true, "dark")].into_iter().fold(
                                menu,
                                |menu, (value, label)| {
                                    let app = theme_app.clone();
                                    menu.item(
                                        PopupMenuItem::new(lang.text(label))
                                            .checked(dark == value)
                                            .on_click(move |_, window, cx| {
                                                app.update(cx, |app, cx| {
                                                    if app.dark != value {
                                                        app.toggle_theme(window, cx);
                                                    }
                                                })
                                                .ok();
                                            }),
                                    )
                                },
                            )
                        },
                    );
                if has_graph {
                    let app = this.clone();
                    menu.separator()
                        .item(
                            PopupMenuItem::new(lang.text("refresh")).on_click(move |_, _, cx| {
                                app.update(cx, |app, cx| app.update_graph(None, cx)).ok();
                            }),
                        )
                } else {
                    menu
                }
            })
    }

    pub(super) fn page_label(&self, task: &Task) -> String {
        task.journal_date()
            .map_or_else(|| task.page().to_owned(), |date| self.locale.journal(date))
    }

    pub(super) fn section_header(
        &self,
        section: Group,
        task: &Task,
        count: usize,
        gap: bool,
        p: Palette,
    ) -> Div {
        let tone = if section == Group::Overdue {
            p.red
        } else {
            p.muted
        };
        let (label, icon) = match section {
            Group::Working => (self.locale.text("working-group"), "icons/pin.svg"),
            Group::Today => (self.locale.text("today-group"), "icons/file-text.svg"),
            Group::Overdue => (self.locale.text("overdue"), "icons/circle-alert.svg"),
            Group::Date(date) => (self.locale.full_date(date), "icons/calendar.svg"),
            Group::Month(date) => (self.locale.month(date), "icons/archive.svg"),
            Group::Page | Group::Activity => (self.page_label(task), "icons/file-text.svg"),
        };
        div()
            .when(gap, |el| el.pt(px(if self.compact { 20. } else { 32. })))
            .pb_2()
            .px_3()
            .border_b_1()
            .border_color(rgb(p.line))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(tone))
            .child(glyph(icon, 14., tone))
            .child(label)
            .child(div().text_color(rgb(p.faint)).child(count.to_string()))
    }
}
