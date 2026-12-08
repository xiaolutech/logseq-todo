use gpui::{Context, Div, FontWeight, ImageSource, SharedString, div, prelude::*, px, rgb};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use gpui_component::Disableable;
use gpui_component::{
    Selectable as _, Sizable,
    button::{Button, ButtonVariants},
    text::{TextView, TextViewStyle},
};
use logseq_todo::tasks::Task;

use super::super::{Group, TodoApp, updates::Status};
use crate::ui::theme::{Palette, Tokens, mix};
use crate::ui::widgets::glyph;
use crate::update::{VERSION, localized_notes};

impl TodoApp {
    pub(super) fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        // One click, one destination: the gear shows the settings page and lights up while it is
        // open, so the page is a place in the window rather than a window of its own.
        Button::new("settings")
            .debug_selector(|| "settings".into())
            .small()
            .ghost()
            .h(px(28.))
            .w(px(28.))
            .icon(gpui_component::Icon::empty().path("icons/settings.svg"))
            .when(self.settings, |button| button.selected(true))
            .accessibility_label(lang.text("settings"))
            .tooltip(lang.text("settings"))
            .on_click(cx.listener(|app, _, window, cx| app.toggle_settings(window, cx)))
    }

    pub(super) fn update_notice(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let lang = self.locale;
        let (message, action) = match &self.updates.status {
            Status::Idle | Status::Checking(false) => return None,
            Status::Checking(true) => (lang.text("update-checking"), None),
            Status::Current => (lang.text("update-current"), None),
            Status::CheckFailed => (lang.text("update-check-failed"), None),
            Status::Available(release, can_install) => (
                lang.variable("update-available", "version", release.version.to_string()),
                Some(lang.text(if *can_install {
                    "update-install"
                } else {
                    "update-release"
                })),
            ),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::Installing => (lang.text("update-installing"), None),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::InstallFailed(_) => (
                lang.text("update-install-failed"),
                Some(lang.text("update-release")),
            ),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::Restart(_, failed) => {
                let can_restart = self.can_restart_update();
                let message = if cfg!(target_os = "windows") {
                    if *failed {
                        "update-windows-launch-failed"
                    } else if can_restart {
                        "update-windows-ready"
                    } else {
                        "update-windows-finish-editing"
                    }
                } else if *failed {
                    "update-restart-failed"
                } else if can_restart {
                    "update-installed"
                } else {
                    "update-finish-editing"
                };
                return Some(
                    Self::update_banner(lang.text(message), p).child(
                        Button::new("restart-update")
                            .small()
                            .ghost()
                            .label(lang.text(if cfg!(target_os = "windows") {
                                "update-windows-launch"
                            } else {
                                "update-restart"
                            }))
                            .disabled(!can_restart)
                            .on_click(cx.listener(|app, _, _, cx| app.restart_after_update(cx))),
                    ),
                );
            }
        };
        let notes = match &self.updates.status {
            Status::Available(release, _) => release.notes.as_deref(),
            _ => None,
        };
        let banner = Self::update_banner(message, p)
            .when_some(action, |el, label| {
                el.child(
                    Button::new("get-update")
                        .small()
                        .ghost()
                        .label(label)
                        .on_click(cx.listener(|app, _, _, cx| app.get_update(cx))),
                )
            })
            .when(self.updates.status.can_dismiss(), |el| {
                el.child(
                    Button::new("dismiss-update")
                        .small()
                        .ghost()
                        .label("×")
                        .tooltip(lang.text("update-dismiss"))
                        .accessibility_label(lang.text("update-dismiss"))
                        .on_click(cx.listener(|app, _, _, cx| app.dismiss_update_notice(cx))),
                )
            });
        Some(match notes {
            Some(notes) => div().child(banner).child(self.release_notes(
                "pending-release-notes",
                localized_notes(notes, lang.code()).to_owned().into(),
                p,
            )),
            None => banner,
        })
    }

    pub(super) fn whats_new_notice(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let notes = self.updates.whats_new.as_deref()?;
        let lang = self.locale;
        let title = lang.variable("whats-new", "version", VERSION.to_owned());
        Some(
            div()
                .child(
                    Self::update_banner(title, p).child(
                        Button::new("dismiss-whats-new")
                            .debug_selector(|| "dismiss-whats-new".into())
                            .small()
                            .ghost()
                            .label(lang.text("whats-new-dismiss"))
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.dismiss_whats_new(cx);
                                app.focus.focus(window, cx);
                            })),
                    ),
                )
                .child(self.release_notes(
                    "installed-release-notes",
                    localized_notes(notes, lang.code()).to_owned().into(),
                    p,
                )),
        )
    }

    fn release_notes(&self, id: &'static str, notes: SharedString, p: Palette) -> impl IntoElement {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .max_h(px(120.))
            .overflow_y_scroll()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(
                TextView::markdown("release-notes-markdown", notes)
                    .style(TextViewStyle {
                        is_dark: self.dark,
                        ..TextViewStyle::default()
                    })
                    .image_source(|_| ImageSource::Custom(std::sync::Arc::new(|_, _| None)))
                    .link(|link, _| link.url.starts_with("https://").then(|| link.clone())),
            )
    }

    fn update_banner(message: String, p: Palette) -> Div {
        div()
            .mt_3()
            .px_3()
            .py_1()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(6.))
            .bg(rgb(p.blue_tint))
            .text_color(rgb(p.blue_ink))
            .child(div().flex_1().child(message))
    }

    pub(super) fn page_label(&self, task: &Task) -> String {
        super::page_label(task, self.locale)
    }

    pub(super) fn section_header(
        &self,
        section: Group,
        task: &Task,
        count: usize,
        p: Palette,
    ) -> Div {
        let (label, icon) = match section {
            Group::Working => (self.locale.text("working-group"), "icons/pin.svg"),
            Group::Today => (self.locale.text("today-group"), "icons/file-text.svg"),
            Group::Date(date) => (self.locale.full_date(date), "icons/calendar.svg"),
            Group::Month(date) => (self.locale.month(date), "icons/archive.svg"),
            Group::Page | Group::Activity => (self.page_label(task), "icons/file-text.svg"),
        };
        div().child(self.section_band(label, icon, count, p))
    }

    /// The completed section is a section like the others; it only differs in label and icon.
    pub(super) fn completed_header(&self, count: usize, p: Palette) -> Div {
        div().child(self.section_band(
            self.locale.text("completed-group"),
            "icons/check.svg",
            count,
            p,
        ))
    }

    /// One section band: a 30px tinted strip with 12px gutters and a hairline underneath.
    /// 20% rail over canvas resolves to #fcfcfd in the light theme. The caller adds the 10px gap
    /// outside the card, so the tint never spills between sections.
    fn section_band(&self, label: String, icon: &'static str, count: usize, p: Palette) -> Div {
        div()
            .min_h(px(30.))
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(12.))
            .bg(mix(p.canvas, p.rail, 0.2))
            .border_b_1()
            .border_color(rgb(p.line))
            .text_size(Tokens::TEXT_BODY_MEDIUM)
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(p.ink))
            .child(glyph(icon, 12., p.faint))
            .child(label)
            .child(
                div()
                    .text_size(Tokens::TEXT_BODY)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(rgb(p.faint))
                    .child(count.to_string()),
            )
    }
}
