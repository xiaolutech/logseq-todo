use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};
#[cfg(target_os = "macos")]
use gpui_component::Disableable;
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use logseq_todo::tasks::Task;

use super::super::{Group, TodoApp, updates::Status};
use crate::ui::theme::{Palette, mix};
use crate::ui::widgets::glyph;

impl TodoApp {
    pub(super) fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.locale;
        let has_graph = self.graph_open();
        let can_check = self.updates.status.can_check();
        let open_app = cx.weak_entity();
        let check_app = cx.weak_entity();
        let refresh_app = cx.weak_entity();
        Button::new("settings")
            .small()
            .ghost()
            .icon(gpui_component::Icon::empty().path("icons/settings.svg"))
            .accessibility_label(lang.text("settings"))
            .tooltip(lang.text("settings"))
            .dropdown_menu(move |menu, _window, _cx| {
                let open_app = open_app.clone();
                let check_app = check_app.clone();
                let refresh_app = refresh_app.clone();
                let menu = menu
                    .item(PopupMenuItem::new(lang.text("settings-open")).on_click(
                        move |_, window, cx| {
                            open_app
                                .update(cx, |app, cx| app.open_settings(window, cx))
                                .ok();
                        },
                    ))
                    .separator()
                    .item(
                        PopupMenuItem::new(lang.text("check-for-updates"))
                            .disabled(!can_check)
                            .on_click(move |_, _, cx| {
                                check_app
                                    .update(cx, |app, cx| app.check_for_updates(true, cx))
                                    .ok();
                            }),
                    );
                if has_graph {
                    menu.separator()
                        .item(
                            PopupMenuItem::new(lang.text("refresh")).on_click(move |_, _, cx| {
                                refresh_app
                                    .update(cx, |app, cx| app.update_graph(None, cx))
                                    .ok();
                            }),
                        )
                } else {
                    menu
                }
            })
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
            #[cfg(target_os = "macos")]
            Status::Installing => (lang.text("update-installing"), None),
            #[cfg(target_os = "macos")]
            Status::InstallFailed(_) => (
                lang.text("update-install-failed"),
                Some(lang.text("update-release")),
            ),
            #[cfg(target_os = "macos")]
            Status::Restart(_, failed) => {
                let can_restart = self.can_restart_update();
                let message = if *failed {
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
                            .label(lang.text("update-restart"))
                            .disabled(!can_restart)
                            .on_click(cx.listener(|app, _, _, cx| app.restart_after_update(cx))),
                    ),
                );
            }
        };
        Some(
            Self::update_banner(message, p)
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
        gap: bool,
        p: Palette,
    ) -> Div {
        let (label, icon) = match section {
            Group::Working => (self.locale.text("working-group"), "icons/pin.svg"),
            Group::Today => (self.locale.text("today-group"), "icons/file-text.svg"),
            Group::Date(date) => (self.locale.full_date(date), "icons/calendar.svg"),
            Group::Month(date) => (self.locale.month(date), "icons/archive.svg"),
            Group::Page | Group::Activity => (self.page_label(task), "icons/file-text.svg"),
        };
        // B2 group band: a 30px tinted strip with 12px gutters and a hairline underneath.
        // 20% rail over canvas resolves to #fcfcfd in the light theme; the gap sits outside
        // the band so the tint never spills into the 10px between sections.
        div().when(gap, |el| el.pt(px(10.))).child(
            div()
                .min_h(px(30.))
                .flex()
                .items_center()
                .gap(px(7.))
                .px(px(12.))
                .bg(mix(p.canvas, p.rail, 0.2))
                .border_b_1()
                .border_color(rgb(p.line))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(p.ink))
                .child(glyph(icon, 12., p.faint))
                .child(label)
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(p.faint))
                        .child(count.to_string()),
                ),
        )
    }
}
