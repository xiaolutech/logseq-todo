//! The settings page: every choice the app persists, in the window the app already has.
//!
//! It is a surface of the main view, not a second window: the rail keeps its place, the gear lights
//! up while it is open, and Escape (or any view in the rail) returns to the list. The page never
//! owns a copy of the settings; it reads `Config` on every render and writes each change straight
//! back through the app, so what the page shows cannot drift from what is saved.

use std::path::Path;

use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, SharedString, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::{
    Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
};
use logseq_todo::config::{Density, Theme};
use logseq_todo::mcp;
use logseq_todo::tasks::Horizon;

use super::super::{TelemetryUpload, TodoApp};
use crate::locale::Locale;
use crate::ui::appearance::home_path;
use crate::ui::theme::{Palette, Tokens, mix, mixed_color};
use crate::ui::updates::Status;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::ui::updates::{restart_action, restart_copy};
use crate::ui::widgets::glyph;
use crate::ui::workflow::Workflow;
use crate::update::VERSION;
#[cfg(test)]
use gpui_base::TestSupportExt as _;

/// What a choice does when it is picked.
type OnPick = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// One choice in a row of mutually exclusive ones.
struct Choice {
    key: &'static str,
    chosen: bool,
    label: SharedString,
    on_click: OnPick,
}

impl TodoApp {
    /// The page's fixed header: the title and the line that says what this page is.
    fn settings_heading(&self, p: Palette) -> Div {
        let lang = self.locale;
        div()
            .flex_shrink_0()
            .flex()
            .justify_center()
            .bg(rgb(p.canvas))
            .child(
                div()
                    .w_full()
                    .max_w(Tokens::LIST_COLUMN_WIDTH)
                    .px_6()
                    .pt_3()
                    .pb_3()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(p.ink))
                    .child(
                        div()
                            .text_size(Tokens::TEXT_VIEW_HEADING)
                            .font_weight(FontWeight::BOLD)
                            .child(lang.text("settings")),
                    )
                    .child(
                        div()
                            .text_size(Tokens::TEXT_BODY_MEDIUM)
                            .text_color(rgb(p.muted))
                            .child(lang.text("settings-subtitle")),
                    ),
            )
    }

    /// One section: a tinted band and the rows it holds, framed like a page group in the list.
    fn settings_section(&self, title: &str, rows: Vec<Div>, p: Palette) -> Div {
        self.settings_section_with(title, None, rows, p)
    }

    /// The same section, with a state that belongs to the section rather than to a row: what the
    /// graph section is looking at sits in its band, so the rows below hold settings only.
    fn settings_section_with(
        &self,
        title: &str,
        status: Option<AnyElement>,
        rows: Vec<Div>,
        p: Palette,
    ) -> Div {
        div()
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
                    .gap_2()
                    .px(px(12.))
                    .bg(mix(p.canvas, p.rail, 0.2))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.ink))
                    .child(self.locale.text(title))
                    .when_some(status, |el, status| {
                        el.child(
                            div()
                                .ml_auto()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(Tokens::TEXT_SMALL)
                                .font_weight(FontWeight::NORMAL)
                                .text_color(rgb(p.muted))
                                .child(status),
                        )
                    }),
            )
            .children(rows)
    }

    /// One row: what it changes on the left, the control on the right.
    fn settings_row(
        &self,
        label: impl IntoElement,
        hint: Option<String>,
        control: impl IntoElement,
        p: Palette,
    ) -> Div {
        self.settings_row_with_error(label, hint, None, control, p)
    }

    fn settings_row_with_error(
        &self,
        label: impl IntoElement,
        hint: Option<String>,
        error: Option<(&'static str, String)>,
        control: impl IntoElement,
        p: Palette,
    ) -> Div {
        let mut left = div().flex().flex_col().gap_1().flex_1().min_w_0().child(
            div()
                .text_size(Tokens::TEXT_BODY_MEDIUM)
                .text_color(rgb(p.ink))
                .child(label),
        );
        if let Some(hint) = hint {
            left = left.child(
                div()
                    .text_size(Tokens::TEXT_SMALL)
                    .line_height(px(15.))
                    .text_color(rgb(p.muted))
                    .child(hint),
            );
        }
        if let Some((selector, error)) = error {
            left = left.child(
                div()
                    .debug_selector(move || selector.into())
                    .text_size(Tokens::TEXT_SMALL)
                    .line_height(px(15.))
                    .text_color(rgb(p.red))
                    .child(error),
            );
        }
        div()
            .flex()
            .items_center()
            .gap_4()
            .min_h(px(44.))
            .px(px(12.))
            .py(px(5.))
            .child(left)
            .child(control)
    }

    /// A day count's field, with the unit the row's hint spells out.
    fn days_field(&self, id: &'static str, input: &Entity<InputState>, p: Palette) -> Div {
        div()
            .debug_selector(move || id.into())
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(64.)).child(Input::new(input).small()))
            .child(
                div()
                    .text_size(Tokens::TEXT_SMALL)
                    .text_color(rgb(p.muted))
                    .child(self.locale.text("settings-days-unit")),
            )
    }

    /// A failed write, said on the page that caused it: the choice keeps its in-memory value (the
    /// running app already uses it) and the message says it did not reach the config file.
    fn settings_error(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let error = self.error.clone()?;
        Some(
            div()
                .debug_selector(|| "settings-error".into())
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .rounded(Tokens::RADIUS_MD)
                .border_1()
                .border_color(rgb(mixed_color(p.canvas, p.red, 0.25)))
                .bg(rgb(mixed_color(p.canvas, p.red, 0.1)))
                .px_3()
                .py_2()
                .text_size(Tokens::TEXT_BODY_MEDIUM)
                .text_color(rgb(p.red))
                .child(glyph("icons/circle-alert.svg", 16., p.red))
                .child(div().min_w_0().flex_1().child(error))
                .child(
                    Button::new("dismiss-settings-error")
                        .debug_selector(|| "dismiss-settings-error".into())
                        .small()
                        .ghost()
                        .label("×")
                        .tooltip(self.locale.text("close-details"))
                        .accessibility_label(self.locale.text("close-details"))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.error = None;
                            cx.notify();
                        })),
                ),
        )
    }

    fn choices(
        &self,
        id: &'static str,
        options: Vec<Choice>,
        p: Palette,
    ) -> impl IntoElement + use<> {
        div()
            .id(id)
            .flex()
            .flex_wrap()
            .gap_2()
            .children(options.into_iter().map(move |choice| {
                div()
                    .id(SharedString::from(format!("{id}-{}", choice.key)))
                    .debug_selector(move || format!("{id}-{}", choice.key))
                    .px_3()
                    .py_1()
                    .rounded(Tokens::RADIUS_MD)
                    .border_1()
                    .border_color(rgb(if choice.chosen { p.blue } else { p.line }))
                    .bg(rgb(if choice.chosen { p.selected } else { p.canvas }))
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .text_color(rgb(if choice.chosen { p.blue_ink } else { p.ink }))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| (choice.on_click)(window, cx))
                    .child(choice.label)
            }))
    }

    fn choice(
        app: gpui::WeakEntity<Self>,
        key: &'static str,
        chosen: bool,
        label: String,
        pick: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Choice {
        Choice {
            key,
            chosen,
            label: SharedString::from(label),
            on_click: Box::new(move |window, cx| {
                app.update(cx, |todo, cx| pick(todo, window, cx)).ok();
            }),
        }
    }

    /// A check's answer said in the row that asked: an optional glyph and the words carry the
    /// state, the selector carries it to the tests.
    fn update_status(
        &self,
        selector: &'static str,
        icon: Option<(&'static str, u32)>,
        text: String,
        color: u32,
    ) -> Div {
        div()
            .debug_selector(move || selector.into())
            .flex()
            .items_center()
            .gap(px(5.))
            .flex_shrink_0()
            .text_size(Tokens::TEXT_BODY_MEDIUM)
            .text_color(rgb(color))
            .when_some(icon, |el, (path, color)| el.child(glyph(path, 13., color)))
            .child(text)
    }

    fn update_check_button(
        &self,
        id: &'static str,
        label: String,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .label(label)
            .on_click(cx.listener(|app, _, _window, cx| app.check_for_updates(true, cx)))
    }

    /// The update row's control: the switch, then the answer to the last check and the one action
    /// that answer allows. Idle, and an automatic check in flight, keep the plain Check for updates button.
    ///
    /// The answer lives here rather than in a banner under the row so a check never changes the
    /// page's height; the long-form install notice stays on the release notes page.
    fn update_control(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let automatic = self.config.automatic_updates;
        let mut control = div()
            .debug_selector(|| "settings-update-actions".into())
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("settings-automatic-updates")
                    .small()
                    .when(automatic, |button| button.primary())
                    .when(!automatic, |button| button.ghost())
                    .label(lang.text(if automatic {
                        "settings-on"
                    } else {
                        "settings-off"
                    }))
                    .on_click(cx.listener(|app, _, _window, cx| {
                        app.toggle_automatic_updates(cx);
                    })),
            );
        match &self.updates.status {
            Status::Idle | Status::Checking(false) => {
                control = control.child(self.update_check_button(
                    "settings-check-updates",
                    lang.text("check-for-updates"),
                    cx,
                ));
            }
            Status::Checking(true) => {
                control = control.child(self.update_status(
                    "settings-update-status-checking",
                    None,
                    lang.text("update-checking-short"),
                    p.muted,
                ));
            }
            Status::Current => {
                control = control
                    .child(self.update_status(
                        "settings-update-status-current",
                        Some(("icons/check.svg", p.green)),
                        lang.text("update-current-short"),
                        p.muted,
                    ))
                    .child(self.update_check_button(
                        "settings-check-updates",
                        lang.text("update-check-again"),
                        cx,
                    ));
            }
            Status::CheckFailed => {
                control = control
                    .child(self.update_status(
                        "settings-update-status-failed",
                        Some(("icons/circle-alert.svg", p.red)),
                        lang.text("update-check-failed-short"),
                        p.red,
                    ))
                    .child(self.update_check_button(
                        "settings-check-updates",
                        lang.text("update-retry"),
                        cx,
                    ));
            }
            Status::Available(release, can_install) => {
                let version = lang.variable(
                    "update-available-short",
                    "version",
                    release.version.to_string(),
                );
                let mut actions = control
                    .child(self.update_status(
                        "settings-update-status-available",
                        None,
                        format!("↑ {version}"),
                        p.blue,
                    ))
                    .child(
                        Button::new("settings-update-whats-new")
                            .debug_selector(|| "settings-update-whats-new".into())
                            .small()
                            .ghost()
                            .label(lang.text("update-whats-new"))
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.open_release_notes(window, cx);
                            })),
                    );
                actions = actions.child(if *can_install {
                    Button::new("settings-update-install")
                        .debug_selector(|| "settings-update-install".into())
                        .small()
                        .primary()
                        .label(lang.text("update-install"))
                        .on_click(cx.listener(|app, _, _window, cx| app.get_update(cx)))
                } else {
                    Button::new("settings-update-release")
                        .debug_selector(|| "settings-update-release".into())
                        .small()
                        .ghost()
                        .label(lang.text("update-release"))
                        .on_click(cx.listener(|app, _, _window, cx| app.get_update(cx)))
                });
                control = actions;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::Installing => {
                control = control.child(self.update_status(
                    "settings-update-status-installing",
                    None,
                    lang.text("update-installing-short"),
                    p.muted,
                ));
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::InstallFailed(_, _) => {
                control = control
                    .child(self.update_status(
                        "settings-update-status-install-failed",
                        Some(("icons/circle-alert.svg", p.red)),
                        lang.text("update-install-failed-short"),
                        p.red,
                    ))
                    .child(
                        Button::new("settings-update-release")
                            .debug_selector(|| "settings-update-release".into())
                            .small()
                            .ghost()
                            .label(lang.text("update-release"))
                            .on_click(cx.listener(|app, _, _window, cx| app.get_update(cx))),
                    );
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Status::Restart(_, failed) => {
                let can_restart = self.can_restart_update();
                let windows = cfg!(target_os = "windows");
                control = control
                    .child(self.update_status(
                        if *failed {
                            "settings-update-status-restart-failed"
                        } else {
                            "settings-update-status-installed"
                        },
                        None,
                        lang.text(restart_copy(windows, *failed, can_restart)),
                        if *failed { p.red } else { p.muted },
                    ))
                    .child(
                        Button::new("settings-restart-update")
                            .debug_selector(|| "settings-restart-update".into())
                            .small()
                            .ghost()
                            .disabled(!can_restart)
                            .label(lang.text(restart_action(windows)))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.restart_after_update(cx);
                            })),
                    );
            }
        }
        control
    }

    pub(super) fn settings_page(
        &self,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lang = self.locale;
        let config = &self.config;
        let app = cx.entity().downgrade();

        let themes = [Theme::Light, Theme::Dark, Theme::System]
            .into_iter()
            .map(|value| {
                let app = app.clone();
                Self::choice(
                    app,
                    match value {
                        Theme::Light => "light",
                        Theme::Dark => "dark",
                        Theme::System => "system",
                    },
                    config.theme == value,
                    lang.text(match value {
                        Theme::Light => "settings-theme-light",
                        Theme::Dark => "settings-theme-dark",
                        Theme::System => "settings-theme-system",
                    }),
                    move |todo, window, cx| todo.set_theme(value, window, cx),
                )
            })
            .collect();

        let densities = [Density::Comfortable, Density::Compact]
            .into_iter()
            .map(|value| {
                let app = app.clone();
                Self::choice(
                    app,
                    match value {
                        Density::Comfortable => "comfortable",
                        Density::Compact => "compact",
                    },
                    config.density == value,
                    lang.text(match value {
                        Density::Comfortable => "comfortable",
                        Density::Compact => "compact",
                    }),
                    move |todo, _window, cx| todo.set_density(value, cx),
                )
            })
            .collect();

        let languages = Locale::available()
            .map(|value| {
                let app = app.clone();
                Self::choice(
                    app,
                    value.code(),
                    config
                        .language
                        .as_deref()
                        .is_some_and(|code| code.eq_ignore_ascii_case(value.code())),
                    value.text("language-name"),
                    move |todo, window, cx| todo.switch_language(value, window, cx),
                )
            })
            .collect();

        let updates_control = self.update_control(p, cx);

        let cards_enabled = config.cards_enabled;
        let cards_toggle = Button::new("settings-cards-toggle")
            .small()
            .when(cards_enabled, |button| button.primary())
            .when(!cards_enabled, |button| button.ghost())
            .label(lang.text(if cards_enabled {
                "settings-on"
            } else {
                "settings-off"
            }))
            .on_click(cx.listener(|app, _, _, cx| app.toggle_cards(cx)));
        let cards = self.settings_section(
            "cards",
            vec![self.settings_row(
                lang.text("cards"),
                Some(lang.text("settings-cards-hint")),
                cards_toggle,
                p,
            )],
            p,
        );
        // What the window is looking at is section state, not a setting: it sits in the band, and
        // the row below holds the one graph choice the page makes.
        let open_graph = self.root.as_deref().or(self.opening.as_deref());
        let rescan = Button::new("settings-rescan-graph")
            .debug_selector(|| "settings-rescan-graph".into())
            .small()
            .ghost()
            .text_color(rgb(p.blue))
            .disabled(open_graph.is_none())
            .label(lang.text("settings-graph-rescan"))
            .on_click(cx.listener(|app, _, _window, cx| app.update_graph(None, cx)));
        let mut graph_band = div().flex().items_center().gap_2().min_w_0();
        if let Some(path) = open_graph {
            graph_band = graph_band.child(
                div()
                    .debug_selector(|| "settings-graph-current".into())
                    .min_w_0()
                    .truncate()
                    .child(lang.variable("settings-graph-current", "path", home_path(path))),
            );
        }
        let graph_band = graph_band.child(rescan).into_any_element();
        let pinned = config.default_graph.is_some();
        let startup = config.default_graph.as_deref().or(open_graph);
        let startup_path = startup.map_or_else(|| lang.text("settings-graph-none"), home_path);
        let startup_note = if pinned {
            div()
                .debug_selector(|| "settings-graph-pinned".into())
                .child(parenthetical(lang, "settings-graph-pinned"))
        } else {
            div()
                .debug_selector(|| "settings-graph-follow".into())
                .child(parenthetical(lang, "settings-graph-follow"))
        };
        let pin = Button::new("settings-graph-pin")
            .debug_selector(|| "settings-graph-pin".into())
            .small()
            .ghost()
            .disabled(!pinned && self.root.is_none())
            .label(lang.text(if pinned {
                "settings-graph-unpin"
            } else {
                "settings-graph-pin"
            }))
            .on_click(cx.listener(|app, _, _window, cx| {
                if app.config.default_graph.is_some() {
                    app.clear_default_graph(cx);
                } else {
                    app.pin_default_graph(cx);
                }
            }));

        // Show what the pane actually uses on this window, so a saved width that is clamped by
        // the current window's room is not mistaken for the rendered width.
        let pane_value = if config.zoom_pane_width.is_some() {
            format!(
                "{} px",
                self.zoom_pane_width(window).as_f32().round() as u32
            )
        } else {
            lang.text("settings-pane-width-value")
        };
        let pane_reset = Button::new("settings-pane-width-reset")
            .debug_selector(|| "settings-pane-width-reset".into())
            .small()
            .ghost()
            .disabled(config.zoom_pane_width.is_none())
            .label(lang.text("settings-pane-width-reset"))
            .on_click(cx.listener(|app, _, _, cx| app.reset_zoom_pane_width(cx)));
        let pane_value_node = div()
            .id("settings-pane-width-value")
            .debug_selector(|| "settings-pane-width-value".into())
            .aria_value(pane_value.clone())
            .text_size(Tokens::TEXT_SMALL)
            .text_color(rgb(p.muted))
            .child(pane_value);
        #[cfg(test)]
        let pane_value_node = pane_value_node.test_support();
        let appearance = self.settings_section(
            "settings-appearance",
            vec![
                self.settings_row(
                    lang.text("settings-theme"),
                    None,
                    self.choices("settings-theme", themes, p),
                    p,
                ),
                self.settings_row(
                    lang.text("settings-density"),
                    None,
                    self.choices("settings-density", densities, p),
                    p,
                ),
                self.settings_row(
                    lang.text("settings-language"),
                    None,
                    self.choices("settings-language", languages, p),
                    p,
                ),
                self.settings_row(
                    lang.text("settings-pane-width"),
                    Some(lang.text("settings-pane-width-hint")),
                    div()
                        .debug_selector(|| "settings-pane-width".into())
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(pane_value_node)
                        .child(pane_reset),
                    p,
                ),
            ],
            p,
        );
        // The two windows the planning views look through, stated as the days they are: the hint
        // repeats the count the views actually use, so a value held to its limit says so.
        let horizon = self.horizon();
        let workflow = self.workflow_settings(p, cx);
        let views = self.settings_section(
            "settings-views",
            vec![
                self.settings_row(
                    lang.text("settings-due-soon"),
                    Some(lang.variable(
                        "settings-due-soon-hint",
                        "days",
                        horizon.due_soon().to_string(),
                    )),
                    self.days_field("settings-due-soon", &self.due_soon_days, p),
                    p,
                ),
                self.settings_row(
                    lang.text("settings-upcoming"),
                    Some(lang.variable(
                        "settings-upcoming-hint",
                        "days",
                        horizon.upcoming().to_string(),
                    )),
                    self.days_field("settings-upcoming", &self.upcoming_days, p),
                    p,
                ),
            ],
            p,
        );
        let release_notes = Button::new("settings-release-notes")
            .debug_selector(|| "settings-release-notes".into())
            .small()
            .ghost()
            .text_color(rgb(p.blue))
            .label(lang.text("release-notes-history"))
            .on_click(cx.listener(|app, _, window, cx| app.open_release_notes(window, cx)));
        // The check is answered in the row that asked, so the section keeps the height it had
        // before the check; the version row below stays the way into the whole history.
        let update_rows = vec![
            self.settings_row(
                lang.text("automatic-update-checks"),
                Some(lang.text("settings-updates-hint")),
                updates_control,
                p,
            ),
            self.settings_row(format!("Logseq Todo {VERSION}"), None, release_notes, p),
        ];
        let behaviour = self.settings_section("settings-updates", update_rows, p);
        let graph = self.settings_section_with(
            "settings-graph",
            Some(graph_band),
            vec![
                self.settings_row(
                    lang.text("settings-graph-startup"),
                    None,
                    div()
                        .debug_selector(|| "settings-graph-startup".into())
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .debug_selector(|| "settings-graph-startup-value".into())
                                .text_size(Tokens::TEXT_BODY_MEDIUM)
                                .text_color(rgb(p.ink))
                                .max_w(px(280.))
                                .min_w_0()
                                .truncate()
                                .child(startup_path),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(Tokens::TEXT_SMALL)
                                .text_color(rgb(p.muted))
                                .child(startup_note),
                        )
                        .child(pin),
                    p,
                ),
            ],
            p,
        );
        let mcp_section = self.mcp_settings(p, cx);
        let telemetry_section = self.telemetry_settings(p, cx);
        let about = self.settings_section(
            "settings-about",
            vec![
                self.settings_row(
                    format!("Logseq Todo {}", crate::update::VERSION),
                    None,
                    div()
                        .debug_selector(|| "settings-version".into())
                        .text_size(Tokens::TEXT_SMALL)
                        .text_color(rgb(p.muted))
                        .child("https://github.com/xiaolutech/logseq-todo"),
                    p,
                ),
            ],
            p,
        );

        let error = self.settings_error(p, cx);
        let watch_failure = self.watch_failure.clone();
        div()
            .id("settings-page")
            .debug_selector(|| "settings-page".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .child(self.settings_heading(p))
            .child(
                div()
                    .id("settings-body")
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
                                .when_some(error, |el, error| el.child(error))
                                .when_some(watch_failure, |el, failure| {
                                    el.child(self.watch_banner(failure, p, cx))
                                })
                                .child(appearance)
                                .child(workflow)
                                .child(views)
                                .child(behaviour)
                                .child(cards)
                                .child(graph)
                                .child(mcp_section)
                                .child(telemetry_section)
                                .child(about),
                        ),
                    ),
            )
    }

    fn telemetry_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let enabled = self.config.telemetry;
        let toggle = Button::new("settings-telemetry-toggle")
            .debug_selector(|| "settings-telemetry-toggle".into())
            .small()
            .when(enabled, |button| button.primary())
            .when(!enabled, |button| button.ghost())
            .label(lang.text(if enabled {
                "settings-on"
            } else {
                "settings-off"
            }))
            .on_click(cx.listener(|app, _, _window, cx| app.toggle_telemetry(cx)));
        let sending = matches!(self.telemetry_status, Some(TelemetryUpload::Sending));
        let upload = Button::new("settings-telemetry-upload")
            .debug_selector(|| "settings-telemetry-upload".into())
            .small()
            .ghost()
            .disabled(sending)
            .label(lang.text(if sending {
                "settings-telemetry-sending"
            } else {
                "settings-telemetry-upload-button"
            }))
            .on_click(cx.listener(|app, _, _window, cx| app.upload_diagnostics(cx)));
        let status = match &self.telemetry_status {
            Some(TelemetryUpload::Sending) => None,
            Some(TelemetryUpload::Sent) => Some((lang.text("settings-telemetry-sent"), p.green)),
            Some(TelemetryUpload::Failed(error)) => Some((
                lang.variable("settings-telemetry-failed", "detail", error.clone()),
                p.red,
            )),
            None => None,
        };
        let upload_control = div()
            .flex()
            .flex_col()
            .items_end()
            .gap_1()
            .child(upload)
            .when_some(status, |el, (text, color)| {
                el.child(
                    div()
                        .debug_selector(|| "settings-telemetry-status".into())
                        .text_size(Tokens::TEXT_SMALL)
                        .text_color(rgb(color))
                        .child(text),
                )
            });
        self.settings_section(
            "settings-telemetry",
            vec![
                self.settings_row(
                    lang.text("settings-telemetry-enabled"),
                    Some(lang.text("settings-telemetry-hint")),
                    toggle,
                    p,
                ),
                self.settings_row(
                    lang.text("settings-telemetry-upload"),
                    Some(lang.text("settings-telemetry-upload-hint")),
                    upload_control,
                    p,
                ),
            ],
            p,
        )
    }

    fn mcp_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let mcp_enabled = self.config.mcp.enabled;
        let advanced = Button::new("settings-mcp-advanced")
            .debug_selector(|| "settings-mcp-advanced".into())
            .small()
            .ghost()
            .icon(if self.mcp_advanced_open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .label(lang.text("settings-advanced"))
            .on_click(cx.listener(|app, _, window, cx| {
                app.set_mcp_advanced_open(!app.mcp_advanced_open, window, cx);
                cx.notify();
            }));
        let mut rows = vec![
            self.settings_row(
                lang.text("settings-mcp-enabled"),
                Some(lang.text("settings-mcp-hint")),
                div()
                    .debug_selector(|| "settings-mcp-enabled".into())
                    .child(
                        Button::new("settings-mcp-enabled")
                            .small()
                            .when(mcp_enabled, |button| button.primary())
                            .when(!mcp_enabled, |button| button.ghost())
                            .label(lang.text(if mcp_enabled {
                                "settings-on"
                            } else {
                                "settings-off"
                            }))
                            .on_click(cx.listener(|app, _, _window, cx| app.toggle_mcp(cx))),
                    ),
                p,
            ),
            div().px(px(12.)).py(px(5.)).child(advanced),
        ];
        if self.mcp_advanced_open {
            rows.extend(self.mcp_advanced_rows(p, cx));
        }
        self.settings_section("settings-mcp", rows, p)
    }

    fn workflow_settings(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        let app = cx.entity().downgrade();
        let choices = [
            (Workflow::Todo, "todo", "settings-workflow-todo"),
            (Workflow::Now, "now", "settings-workflow-now"),
        ]
        .into_iter()
        .map(|(workflow, key, label)| {
            Self::choice(
                app.clone(),
                key,
                workflow == self.workflow,
                lang.text(label),
                move |app, _, cx| app.set_workflow(workflow, cx),
            )
        })
        .collect();
        let has_graph = self.root.is_some() && self.opening.is_none();
        let workflow = if has_graph {
            let value = logseq_graph::source::PreferredWorkflow::from(self.workflow);
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(self.choices("settings-workflow", choices, p))
                .child(
                    div()
                        .text_size(Tokens::TEXT_SMALL)
                        .text_color(rgb(p.muted))
                        .child(format!(":preferred-workflow :{}", value.as_str())),
                )
        } else {
            div()
                .text_size(Tokens::TEXT_SMALL)
                .text_color(rgb(p.muted))
                .child(lang.text("settings-workflow-no-graph"))
        };
        let waiting = self.config.show_waiting;
        let toggle = Button::new("settings-show-waiting")
            .debug_selector(|| "settings-show-waiting".into())
            .small()
            .when(waiting, |button| button.primary())
            .when(!waiting, |button| button.ghost())
            .label(lang.text(if waiting {
                "settings-on"
            } else {
                "settings-off"
            }))
            .on_click(cx.listener(|app, _, window, cx| {
                let waiting = app.config.show_waiting;
                app.save_config(
                    |config| config.show_waiting = !waiting,
                    "error-save-settings",
                );
                if waiting && app.view == logseq_todo::tasks::View::Waiting {
                    let surface = app.surface;
                    app.switch_view(logseq_todo::tasks::View::Today, window, cx);
                    app.surface = surface;
                }
                cx.notify();
            }));
        self.settings_section(
            "settings-workflow",
            vec![
                self.settings_row(
                    lang.text("settings-workflow"),
                    Some(lang.text("settings-workflow-hint")),
                    workflow,
                    p,
                ),
                self.settings_row(
                    lang.text("settings-show-waiting"),
                    Some(lang.text("settings-show-waiting-hint")),
                    toggle,
                    p,
                ),
            ],
            p,
        )
    }

    fn mcp_advanced_rows(&self, p: Palette, cx: &mut Context<Self>) -> [Div; 5] {
        let lang = self.locale;
        let endpoint = mcp::endpoint_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| text.lines().next().map(str::to_owned))
            .unwrap_or_else(|| lang.text("mcp-not-listening"));
        let masked = self.mcp_token.read(cx).presentation().is_masked();
        let (icon, label) = if masked {
            (IconName::Eye, lang.text("settings-mcp-show-token"))
        } else {
            (IconName::EyeOff, lang.text("settings-mcp-hide-token"))
        };
        let reveal = Button::new("settings-mcp-reveal-token")
            .small()
            .ghost()
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label)
            .on_click(cx.listener(|app, _, window, cx| {
                app.mcp_token.update(cx, |state, cx| {
                    state.set_masked(!state.presentation().is_masked(), window, cx);
                });
                cx.notify();
            }));
        [
            self.settings_row_with_error(
                lang.text("settings-mcp-port"),
                Some(lang.text("settings-mcp-port-hint")),
                self.mcp_port_error
                    .as_ref()
                    .map(|(_, error)| ("settings-mcp-port-error", error.clone())),
                div()
                    .debug_selector(|| "settings-mcp-port".into())
                    .w(px(110.))
                    .child(Input::new(&self.mcp_port).small()),
                p,
            ),
            self.settings_row_with_error(
                lang.text("settings-mcp-token"),
                Some(lang.text("settings-mcp-token-hint")),
                self.mcp_token_error
                    .as_ref()
                    .map(|(_, error)| ("settings-mcp-token-error", error.clone())),
                div()
                    .debug_selector(|| "settings-mcp-token".into())
                    .w(px(170.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(Input::new(&self.mcp_token).small()),
                    )
                    .child(reveal),
                p,
            ),
            self.settings_row(
                lang.text("settings-mcp-current"),
                None,
                div()
                    .text_size(Tokens::TEXT_SMALL)
                    .text_color(rgb(p.muted))
                    .child(endpoint),
                p,
            ),
            div()
                .debug_selector(|| "settings-mcp-command".into())
                .px(px(12.))
                .py(px(5.))
                .flex()
                .flex_col()
                .gap_1()
                .text_size(Tokens::TEXT_SMALL)
                .text_color(rgb(p.muted))
                .child(
                    div()
                        .text_size(Tokens::TEXT_BODY_MEDIUM)
                        .text_color(rgb(p.ink))
                        .child(lang.text("settings-mcp-command")),
                )
                .child(lang.text("settings-mcp-command-hint"))
                .child(mcp_client_executable(
                    std::env::current_exe().ok().as_deref(),
                )),
            self.settings_row(
                lang.text("settings-mcp-arguments"),
                None,
                div()
                    .debug_selector(|| "settings-mcp-arguments".into())
                    .text_size(Tokens::TEXT_SMALL)
                    .text_color(rgb(p.muted))
                    .child("--mcp-stdio"),
                p,
            ),
        ]
    }

    pub(in crate::ui) fn set_mcp_advanced_open(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mcp_advanced_open = open;
        if !open {
            self.mcp_token
                .update(cx, |state, cx| state.set_masked(true, window, cx));
        }
    }

    /// The today window: a keystroke that is not a day count leaves the saved window alone.
    pub(in crate::ui) fn set_due_soon_days(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(days) = days_from(value) else {
            return;
        };
        if self.config.due_soon_days == days {
            return;
        }
        self.save_config(|config| config.due_soon_days = days, "error-save-settings");
        cx.notify();
    }

    /// The upcoming window, saved the same way and read by every view that looks days ahead.
    pub(in crate::ui) fn set_upcoming_days(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(days) = days_from(value) else {
            return;
        };
        if self.config.upcoming_days == days {
            return;
        }
        self.save_config(|config| config.upcoming_days = days, "error-save-settings");
        cx.notify();
    }

    /// The port field: committed on Enter or blur, showing a validation error when out of range.
    pub(in crate::ui) fn set_mcp_port(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(port) = port_from(value) else {
            self.mcp_port_error = Some((
                value.to_owned(),
                self.locale.text("settings-mcp-port-invalid"),
            ));
            cx.notify();
            return;
        };
        let cleared = self.mcp_port_error.take().is_some();
        if self.config.mcp.port == port {
            if cleared {
                cx.notify();
            }
            return;
        }
        self.save_config(|config| config.mcp.port = port, "error-save-settings");
        self.restart_mcp(cx);
    }

    pub(in crate::ui) fn set_mcp_token(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(token) = token_from(value) else {
            self.mcp_token_error = Some((
                value.to_owned(),
                self.locale.text("settings-mcp-token-invalid"),
            ));
            cx.notify();
            return;
        };
        let cleared = self.mcp_token_error.take().is_some();
        if self.config.mcp.token == token {
            if cleared {
                cx.notify();
            }
            return;
        }
        self.save_config(
            |config| config.mcp.token = token.clone(),
            "error-save-settings",
        );
        self.restart_mcp(cx);
    }

    /// Pin the graph this window has open as the one startup opens first.
    pub(super) fn pin_default_graph(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.save_config(
            |config| config.default_graph = Some(root.clone()),
            "error-save-settings",
        );
        cx.notify();
    }

    pub(super) fn clear_default_graph(&mut self, cx: &mut Context<Self>) {
        self.save_config(|config| config.default_graph = None, "error-save-settings");
        cx.notify();
    }

    /// Switching the server off takes effect on the next launch; the listen socket is opened once.
    pub(super) fn toggle_mcp(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.config.mcp.enabled;
        self.save_config(|config| config.mcp.enabled = enabled, "error-save-settings");
        self.restart_mcp(cx);
    }

    pub(super) fn toggle_telemetry(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.config.telemetry;
        self.save_config(|config| config.telemetry = enabled, "error-save-settings");
        logseq_todo::telemetry::set_enabled(enabled);
        cx.notify();
    }

    /// Send the local diagnostic trail once, whether or not automatic reporting is on.
    pub(super) fn upload_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.telemetry_status = Some(TelemetryUpload::Sending);
        cx.notify();
        let operation = cx
            .background_executor()
            .spawn(async { logseq_todo::telemetry::upload_now() });
        cx.spawn(async move |this, cx| {
            let result = operation.await;
            this.update(cx, |app, cx| {
                app.telemetry_status = Some(match result {
                    Ok(()) => TelemetryUpload::Sent,
                    Err(error) => TelemetryUpload::Failed(error),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// A phrase as a parenthetical in the locale's own punctuation: Chinese sets full-width marks,
/// English its own.
fn parenthetical(lang: Locale, key: &str) -> String {
    let text = lang.text(key);
    if lang.code().starts_with("zh") {
        format!("（{text}）")
    } else {
        format!("({text})")
    }
}

fn mcp_client_executable(executable: Option<&Path>) -> String {
    executable.map_or_else(
        || "logseq-todo".to_owned(),
        |path| path.display().to_string(),
    )
}

/// The port a keystroke means.
///
/// `None` means "leave the saved port alone": dropping a working setting because the field is
/// mid-edit is worse than ignoring the keystroke. `Some(None)` is a deliberate clear.
fn port_from(value: &str) -> Option<Option<u16>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Some(None)
    } else {
        trimmed.parse::<u16>().ok().map(Some)
    }
}

/// The token a committed field means: blank clears it, spaces or control chars are rejected.
fn token_from(value: &str) -> Option<Option<String>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Some(None)
    } else if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        None
    } else {
        Some(Some(trimmed.to_owned()))
    }
}

/// The day count a keystroke means.
///
/// `None` means "leave the saved window alone": a field mid-edit, or a number no window could be,
/// must not narrow a working setting. The views hold a saved value to the same range, so what
/// reaches the config here is already what they read.
fn days_from(value: &str) -> Option<i64> {
    let days = value.trim().parse::<i64>().ok()?;
    (0..=Horizon::MAX).contains(&days).then_some(days)
}

#[cfg(test)]
mod tests {
    use super::{Path, days_from, mcp_client_executable, port_from, token_from};

    #[test]
    fn a_day_count_that_is_not_a_window_leaves_the_saved_one_alone() {
        assert_eq!(days_from("5"), Some(5));
        assert_eq!(days_from(" 30 "), Some(30));
        assert_eq!(days_from("0"), Some(0), "a window of no days is a choice");
        assert_eq!(days_from("365"), Some(365));
        assert_eq!(days_from("366"), None);
        assert_eq!(days_from("-1"), None);
        assert_eq!(days_from("5d"), None);
        assert_eq!(days_from(""), None, "a half-typed field is not a window");
    }

    #[test]
    fn mcp_client_executable_keeps_spaces_without_quotes_and_falls_back_to_the_program_name() {
        let path = Path::new("/Applications/Logseq Todo/logseq-todo");
        assert_eq!(
            mcp_client_executable(Some(path)),
            "/Applications/Logseq Todo/logseq-todo"
        );
        assert_eq!(
            mcp_client_executable(Some(Path::new("/bin/logseq-todo"))),
            "/bin/logseq-todo"
        );
        assert_eq!(mcp_client_executable(None), "logseq-todo");
    }

    #[test]
    fn a_port_that_is_not_a_port_leaves_the_saved_one_alone() {
        assert_eq!(port_from("41234"), Some(Some(41234)));
        assert_eq!(port_from("  41234 "), Some(Some(41234)));
        assert_eq!(port_from(""), Some(None), "blank asks for a free port");
        assert_eq!(port_from("   "), Some(None));
        assert_eq!(port_from("70000"), None, "out of range is not a port");
        assert_eq!(port_from("12ab"), None);
        assert_eq!(port_from("-1"), None);
    }

    #[test]
    fn a_token_rejects_spaces_and_control_characters() {
        assert_eq!(
            token_from("secret-123"),
            Some(Some("secret-123".to_owned()))
        );
        assert_eq!(token_from("  secret  "), Some(Some("secret".to_owned())));
        assert_eq!(token_from(""), Some(None));
        assert_eq!(token_from("   "), Some(None));
        assert_eq!(token_from("bad token"), None);
        assert_eq!(token_from("bad\ntoken"), None);
    }
}
