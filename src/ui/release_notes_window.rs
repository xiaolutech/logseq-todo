use gpui::{
    Bounds, Context, Div, FontWeight, ImageSource, Render, SharedString, Subscription, WeakEntity,
    Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_component::{
    Root, Sizable,
    button::{Button, ButtonVariants},
    text::{TextView, TextViewStyle},
};

use super::{TodoApp, theme::Palette, updates::Status};
use crate::{
    locale::Locale,
    update::{self, VERSION},
};

#[derive(Clone, Copy)]
pub(super) enum Selection {
    Current,
    Available,
}

impl TodoApp {
    pub(super) fn open_release_notes(&mut self, selection: Selection, cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        let locale = self.locale;
        cx.defer(move |cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(960.), px(660.)),
                        cx,
                    ))),
                    window_min_size: Some(size(px(600.), px(420.))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some(locale.text("release-notes").into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| ReleaseNotesView::new(app, selection, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .detach_and_log_err(cx);
        });
    }
}

struct Entry<'a> {
    version: String,
    date: Option<chrono::NaiveDate>,
    notes: Option<&'a str>,
    kind: EntryKind,
}

#[derive(Clone, Copy)]
enum EntryKind {
    Available(bool),
    Current,
    Previous,
}

fn entries(app: &TodoApp) -> Vec<Entry<'_>> {
    let mut entries = Vec::new();
    if let Status::Available(release, can_install) = &app.updates.status {
        entries.push(Entry {
            version: release.version.to_string(),
            date: None,
            notes: release.notes.as_deref(),
            kind: EntryKind::Available(*can_install),
        });
    }
    let history = update::changelog();
    let current = history
        .iter()
        .find(|entry| entry.version.to_string() == VERSION);
    entries.push(Entry {
        version: VERSION.to_owned(),
        date: current.and_then(|entry| entry.date),
        notes: app.updates.installed_notes.as_deref(),
        kind: EntryKind::Current,
    });
    entries.extend(history.iter().filter_map(|entry| {
        let version = entry.version.to_string();
        (version != VERSION).then_some(Entry {
            version,
            date: entry.date,
            notes: Some(&entry.notes),
            kind: EntryKind::Previous,
        })
    }));
    entries
}

struct ReleaseNotesView {
    app: WeakEntity<TodoApp>,
    selected: Option<String>,
    initial: Selection,
    _app_observer: Option<Subscription>,
}

impl ReleaseNotesView {
    fn new(app: WeakEntity<TodoApp>, initial: Selection, cx: &mut Context<Self>) -> Self {
        let observer = app
            .upgrade()
            .map(|app| cx.observe(&app, |_, _, cx| cx.notify()));
        Self {
            app,
            selected: None,
            initial,
            _app_observer: observer,
        }
    }

    fn badge(kind: EntryKind, locale: Locale, p: Palette) -> Option<Div> {
        let (key, bg, fg) = match kind {
            EntryKind::Available(_) => ("release-notes-upcoming", p.blue_tint, p.blue_ink),
            EntryKind::Current => ("release-notes-current", p.canvas, p.muted),
            EntryKind::Previous => return None,
        };
        Some(
            div()
                .flex_shrink_0()
                .rounded(px(5.))
                .px_2()
                .py_0p5()
                .text_xs()
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .child(locale.text(key)),
        )
    }

    fn version_row(
        entry: &Entry<'_>,
        selected: bool,
        locale: Locale,
        p: Palette,
        cx: &Context<Self>,
    ) -> Button {
        let version = entry.version.clone();
        Button::new(SharedString::from(format!("release-version-{version}")))
            .debug_selector(move || format!("release-version-{version}"))
            .ghost()
            .w_full()
            .h(px(60.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(entry.version.clone()),
                            )
                            .children(Self::badge(entry.kind, locale, p)),
                    )
                    .children(entry.date.map(|date| {
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(date.to_string())
                    })),
            )
            .when(selected, |button| button.bg(rgb(p.selected)))
            .on_click(cx.listener({
                let version = entry.version.clone();
                move |view, _, _, cx| {
                    view.selected = Some(version.clone());
                    cx.notify();
                }
            }))
    }

    fn detail(
        &self,
        entry: &Entry<'_>,
        locale: Locale,
        p: Palette,
        dark: bool,
        cx: &Context<Self>,
    ) -> Div {
        let version = entry.version.clone();
        let notes = entry.notes.and_then(|notes| {
            let localized = update::localized_notes(notes, locale.code());
            (!localized.trim().is_empty()).then(|| SharedString::from(localized))
        });
        div()
            .flex()
            .flex_col()
            .gap_6()
            .max_w(px(740.))
            .child(
                div()
                    .pb_5()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .debug_selector(move || {
                                                format!("release-selected-{version}")
                                            })
                                            .text_3xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(entry.version.clone()),
                                    )
                                    .children(Self::badge(entry.kind, locale, p)),
                            )
                            .children(entry.date.map(|date| {
                                div()
                                    .text_sm()
                                    .text_color(rgb(p.muted))
                                    .child(date.to_string())
                            })),
                    )
                    .children(match entry.kind {
                        EntryKind::Available(can_install) => Some(
                            Button::new("install-from-release-notes")
                                .small()
                                .primary()
                                .debug_selector(|| "install-from-release-notes".into())
                                .label(locale.text(if can_install {
                                    "update-install"
                                } else {
                                    "update-release"
                                }))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.app.update(cx, |app, cx| app.get_update(cx)).ok();
                                    if can_install {
                                        window.remove_window();
                                    }
                                })),
                        ),
                        _ => None,
                    }),
            )
            .child(match notes {
                Some(notes) => TextView::markdown(
                    SharedString::from(format!("release-markdown-{}", entry.version)),
                    notes,
                )
                .style(TextViewStyle {
                    is_dark: dark,
                    ..TextViewStyle::default()
                })
                .image_source(|_| ImageSource::Custom(std::sync::Arc::new(|_, _| None)))
                .link(|link, _| link.url.starts_with("https://").then(|| link.clone()))
                .into_any_element(),
                None => div()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(locale.text("release-notes-empty"))
                    .into_any_element(),
            })
    }
}

impl Render for ReleaseNotesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app) = self.app.upgrade() else {
            return div().id("release-notes-window");
        };
        let app = app.read(cx);
        let locale = app.locale;
        let dark = app.dark;
        let p = Palette::new(dark);
        let entries = entries(app);
        let selected = self
            .selected
            .as_deref()
            .and_then(|version| entries.iter().find(|entry| entry.version == version))
            .or_else(|| match self.initial {
                Selection::Available => entries.first(),
                Selection::Current => entries
                    .iter()
                    .find(|entry| matches!(entry.kind, EntryKind::Current)),
            })
            .expect("release notes always include the installed version");
        div()
            .id("release-notes-window")
            .debug_selector(|| "release-notes-window".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .child(
                div()
                    .h(px(64.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_7()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(locale.text("release-notes")),
                    )
                    .child(
                        Button::new("close-release-notes")
                            .small()
                            .ghost()
                            .label(locale.text("release-notes-close"))
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("release-notes-versions")
                            .w(px(236.))
                            .flex_shrink_0()
                            .bg(rgb(p.panel))
                            .border_r_1()
                            .border_color(rgb(p.line))
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .px_2()
                                    .pt_1()
                                    .pb_2()
                                    .text_sm()
                                    .text_color(rgb(p.muted))
                                    .child(locale.text("release-notes-history")),
                            )
                            .children(entries.iter().map(|entry| {
                                Self::version_row(
                                    entry,
                                    entry.version == selected.version,
                                    locale,
                                    p,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "release-detail-{}",
                                selected.version
                            )))
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .px_8()
                            .py_7()
                            .child(self.detail(selected, locale, p, dark, cx)),
                    ),
            )
    }
}
