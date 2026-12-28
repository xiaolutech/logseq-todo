use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use gpui_component::Disableable;
use gpui_component::{
    Selectable as _, Sizable,
    button::{Button, ButtonVariants},
};
use logseq_todo::tasks::Task;

use super::super::{Group, TodoApp, updates::Status};
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::glyph;
use crate::update::VERSION;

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
            .when(self.surface.is_some(), |button| button.selected(true))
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
            Status::InstallFailed(_, detail) => (
                lang.variable("update-install-failed", "detail", detail.clone()),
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
        let has_notes = matches!(
            &self.updates.status,
            Status::Available(release, _) if release.notes.is_some()
        );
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
            .when(has_notes, |el| {
                el.child(
                    Button::new("view-release-notes-update")
                        .debug_selector(|| "view-release-notes".into())
                        .small()
                        .ghost()
                        .label(lang.text("view-release-notes"))
                        .on_click(
                            cx.listener(|app, _, window, cx| app.open_release_notes(window, cx)),
                        ),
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
        Some(banner)
    }

    pub(super) fn whats_new_notice(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        self.updates.whats_new.as_ref()?;
        let lang = self.locale;
        let title = lang.variable("whats-new", "version", VERSION.to_owned());
        Some(
            Self::update_banner(title, p)
                .child(
                    Button::new("view-release-notes-whats-new")
                        .debug_selector(|| "view-release-notes".into())
                        .small()
                        .ghost()
                        .label(lang.text("view-release-notes"))
                        .on_click(
                            cx.listener(|app, _, window, cx| app.open_release_notes(window, cx)),
                        ),
                )
                .child(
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
    }

    fn update_banner(message: String, p: Palette) -> Div {
        div()
            .mt_3()
            .px_3()
            .py_1()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .rounded(px(6.))
            .bg(rgb(p.blue_tint))
            .text_color(rgb(p.blue_ink))
            .child(div().flex_1().min_w(px(160.)).child(message))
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
            Group::Overdue => (self.locale.text("overdue"), "icons/circle-alert.svg"),
            Group::DueSoon => (self.locale.text("due-soon-group"), "icons/calendar.svg"),
            Group::Working => (self.locale.text("working-group"), "icons/pin.svg"),
            Group::Today => (self.locale.text("today-group"), "icons/file-text.svg"),
            Group::Date(date) => (self.locale.full_date(date), "icons/calendar.svg"),
            Group::Month(date) => (self.locale.month(date), "icons/archive.svg"),
            Group::Page | Group::Activity => (self.page_label(task), "icons/file-text.svg"),
        };
        let icon = (!matches!(section, Group::Page | Group::Activity)).then_some(icon);
        self.section_label(label, icon, count, p)
    }

    /// The completed section is a section like the others; it only differs in label and icon.
    pub(super) fn completed_header(&self, count: usize, p: Palette) -> Div {
        self.section_label(
            self.locale.text("completed-group"),
            Some("icons/check.svg"),
            count,
            p,
        )
    }

    fn section_label(
        &self,
        label: String,
        icon: Option<&'static str>,
        count: usize,
        p: Palette,
    ) -> Div {
        div()
            .debug_selector(|| format!("task-section-{label}"))
            .min_h(px(24.))
            .flex()
            .items_center()
            .gap(px(7.))
            .px(Tokens::SPACE_12)
            .text_size(Tokens::TEXT_SMALL)
            .text_color(rgb(p.muted))
            .when_some(icon, |el, icon| {
                el.min_h(px(30.))
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.ink))
                    .child(glyph(icon, 12., p.faint))
            })
            .child(
                div()
                    .debug_selector(|| format!("task-section-label-{label}"))
                    .child(label),
            )
            .child(
                div()
                    .text_size(Tokens::TEXT_SMALL)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(rgb(p.muted))
                    .child(count.to_string()),
            )
    }
}
