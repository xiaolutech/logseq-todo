use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use gpui_component::Disableable;
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::Task;

use super::super::{Group, TodoApp, release_notes_window::Selection, updates::Status};
use crate::ui::theme::{Palette, Tokens, mix};
use crate::ui::widgets::glyph;
use crate::update::VERSION;

impl TodoApp {
    pub(super) fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let app = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                Button::new("settings")
                    .debug_selector(|| "settings".into())
                    .small()
                    .ghost()
                    .h(px(28.))
                    .w(px(28.))
                    .icon(gpui_component::Icon::empty().path("icons/settings.svg"))
                    .accessibility_label(lang.text("settings"))
                    .tooltip(lang.text("settings"))
                    .on_click(cx.listener(|app, _, window, cx| app.open_settings(window, cx))),
            )
            .child(
                Button::new("application-menu")
                    .debug_selector(|| "application-menu".into())
                    .small()
                    .ghost()
                    .h(px(28.))
                    .w(px(28.))
                    .label("⋯")
                    .accessibility_label(lang.text("application-menu"))
                    .tooltip(lang.text("application-menu"))
                    .dropdown_menu(move |menu, _, _| {
                        let app = app.clone();
                        menu.item(PopupMenuItem::new(lang.text("release-notes")).on_click(
                            move |_, _, cx| {
                                app.update(cx, |app, cx| {
                                    app.open_release_notes(Selection::Current, cx)
                                })
                                .ok();
                            },
                        ))
                    }),
            )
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
        Some(
            Self::update_banner(message, p)
                .when(matches!(self.updates.status, Status::Available(..)), |el| {
                    el.debug_selector(|| "available-update-notice".into())
                        .child(Self::view_release_notes(
                            "view-available-notes",
                            Selection::Available,
                            lang,
                            cx,
                        ))
                })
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
                }),
        )
    }

    pub(super) fn whats_new_notice(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        if !self.updates.whats_new {
            return None;
        }
        let lang = self.locale;
        let title = lang.variable("whats-new", "version", VERSION.to_owned());
        Some(
            Self::update_banner(title, p)
                .debug_selector(|| "upgraded-notice".into())
                .child(Self::view_release_notes(
                    "view-installed-notes",
                    Selection::Current,
                    lang,
                    cx,
                ))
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

    fn view_release_notes(
        id: &'static str,
        selection: Selection,
        locale: crate::locale::Locale,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .debug_selector(move || id.into())
            .small()
            .ghost()
            .label(locale.text("view-release-notes"))
            .on_click(cx.listener(move |app, _, _, cx| app.open_release_notes(selection, cx)))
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
            .child(div().flex_1().min_w_0().truncate().child(message))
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
