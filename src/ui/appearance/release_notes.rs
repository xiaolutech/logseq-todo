//! The release notes page: what each version changed, newest first.
//!
//! It is a page under Settings (the gear stays lit, Escape returns to it), reached from the
//! settings page's version row and, when there is news, from the banner at the top of the list.
//! Notes come from the bundled `CHANGELOG.md` and from the release the updater found, so the page
//! can always answer "what changed, and what am I running?" without a network round trip.

use super::super::{TodoApp, updates::Status};
use crate::ui::theme::{Palette, Tokens, mix};
use crate::update::{self, VERSION};
use gpui::{Context, Div, FontWeight, ImageSource, SharedString, div, prelude::*, px, rgb};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    text::{TextView, TextViewStyle},
};

/// What a version is to this install: the update on offer, the running version, or history.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Available(bool),
    Current,
    Previous,
}

struct Entry {
    version: String,
    date: Option<chrono::NaiveDate>,
    notes: String,
    kind: Kind,
    page: Option<String>,
}

impl TodoApp {
    /// Every version the page knows about: the update on offer first, then the changelog.
    fn release_entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut offered = None;
        if let Status::Available(release, can_install) = &self.updates.status {
            offered = Some(release.version.to_string());
            entries.push(Entry {
                version: release.version.to_string(),
                date: None,
                notes: release.notes.clone().unwrap_or_default(),
                kind: Kind::Available(*can_install),
                page: Some(release.page()),
            });
        }
        entries.extend(update::changelog().iter().filter_map(|release| {
            let version = release.version.to_string();
            if offered.as_deref() == Some(version.as_str()) {
                return None;
            }
            let kind = if version == VERSION {
                Kind::Current
            } else {
                Kind::Previous
            };
            Some(Entry {
                version,
                date: release.date,
                notes: release.notes.clone(),
                kind,
                page: None,
            })
        }));
        entries
    }

    /// Once an install starts the offered card leaves the page, so the banner that reports the
    /// install (and finishes it) is shown here too.
    fn install_notice(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let installing = matches!(
            self.updates.status,
            Status::Installing | Status::InstallFailed(..) | Status::Restart(..)
        );
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let installing = false;
        if installing {
            self.update_notice(p, cx)
                .map(|notice| notice.debug_selector(|| "release-notes-update".into()))
        } else {
            None
        }
    }

    fn release_badge(&self, kind: Kind, p: Palette) -> Option<Div> {
        let (key, bg, fg) = match kind {
            Kind::Available(_) => ("release-notes-upcoming", p.blue_tint, p.blue_ink),
            Kind::Current => ("release-notes-current", p.panel, p.muted),
            Kind::Previous => return None,
        };
        Some(
            div()
                .flex_shrink_0()
                .rounded(px(5.))
                .px_2()
                .py(px(2.))
                .text_size(Tokens::TEXT_SMALL)
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .child(self.locale.text(key)),
        )
    }

    fn release_entry(&self, entry: &Entry, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let dark = self.dark;
        let notes = update::localized_notes(&entry.notes, lang.code());
        let notes = SharedString::from(notes.trim().to_owned());
        let page = entry.page.clone();
        let card = div()
            .debug_selector({
                let version = entry.version.clone();
                move || format!("release-notes-{}", version)
            })
            .flex_none()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(Tokens::RADIUS_XL)
            .overflow_hidden()
            .child(
                div()
                    .min_h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .bg(mix(p.canvas, p.rail, 0.2))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        div()
                            .text_size(Tokens::TEXT_BODY_MEDIUM)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.ink))
                            .child(entry.version.clone()),
                    )
                    .children(self.release_badge(entry.kind, p))
                    .when_some(entry.date, |el, date| {
                        el.child(
                            div()
                                .ml_auto()
                                .text_size(Tokens::TEXT_SMALL)
                                .text_color(rgb(p.faint))
                                .child(lang.full_date(date)),
                        )
                    }),
            )
            .child(
                div()
                    .px_3()
                    .py_3()
                    .text_size(Tokens::TEXT_DETAIL_SMALL)
                    .when(notes.is_empty(), |el| {
                        el.text_color(rgb(p.muted))
                            .child(lang.text("release-notes-empty"))
                    })
                    .when(!notes.is_empty(), |el| {
                        el.child(
                            TextView::markdown(
                                SharedString::from(format!("release-markdown-{}", entry.version)),
                                notes,
                            )
                            .style(TextViewStyle {
                                is_dark: dark,
                                ..TextViewStyle::default()
                            })
                            .image_source(|_| ImageSource::Custom(std::sync::Arc::new(|_, _| None)))
                            .link(|link, _| link.url.starts_with("https://").then(|| link.clone())),
                        )
                    }),
            );
        match entry.kind {
            Kind::Available(can_install) => {
                let open = page.clone();
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .px_3()
                        .py_3()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .when(can_install, |el| {
                            el.child(
                                Button::new("release-notes-open")
                                    .small()
                                    .ghost()
                                    .label(lang.text("update-release"))
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        if let Some(page) = &open {
                                            cx.open_url(page);
                                        }
                                        let _ = window;
                                    })),
                            )
                        })
                        .child(
                            Button::new("release-notes-install")
                                .small()
                                .primary()
                                .debug_selector(|| "release-notes-install".into())
                                .label(lang.text(if can_install {
                                    "update-install"
                                } else {
                                    "update-release"
                                }))
                                .on_click(cx.listener(move |app, _, window, cx| {
                                    if can_install {
                                        app.get_update(cx);
                                    } else if let Some(page) = &page {
                                        cx.open_url(page);
                                    }
                                    let _ = window;
                                })),
                        ),
                )
            }
            _ => card,
        }
    }

    pub(super) fn release_notes_page(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lang = self.locale;
        let entries = self.release_entries();
        div()
            .id("release-notes-page")
            .debug_selector(|| "release-notes-page".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .child(
                div().flex_shrink_0().child(
                    div().flex().items_center().h(px(52.)).px_5().child(
                        Button::new("release-notes-back")
                            .debug_selector(|| "release-notes-back".into())
                            .small()
                            .ghost()
                            .icon(gpui_component::Icon::empty().path("icons/chevron-left.svg"))
                            .label(lang.text("settings"))
                            .accessibility_label(lang.text("settings"))
                            .on_click(
                                cx.listener(|app, _, window, cx| app.open_settings(window, cx)),
                            ),
                    ),
                ),
            )
            .child(
                div().flex_shrink_0().flex().justify_center().child(
                    div()
                        .w_full()
                        .max_w(Tokens::LIST_COLUMN_WIDTH)
                        .px_6()
                        .pt_3()
                        .pb_3()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .child(
                            div()
                                .text_size(Tokens::TEXT_VIEW_HEADING)
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(p.ink))
                                .child(lang.text("release-notes")),
                        )
                        .child(
                            div()
                                .text_size(Tokens::TEXT_BODY_MEDIUM)
                                .text_color(rgb(p.muted))
                                .child(lang.text("release-notes-history")),
                        )
                        .children(self.install_notice(p, cx)),
                ),
            )
            .child(
                div()
                    .id("release-notes-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div().flex().justify_center().child(
                            div()
                                .w_full()
                                .max_w(Tokens::LIST_COLUMN_WIDTH)
                                .px_6()
                                .pt_5()
                                .pb_6()
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .children(
                                    entries.iter().map(|entry| self.release_entry(entry, p, cx)),
                                ),
                        ),
                    ),
            )
    }
}
