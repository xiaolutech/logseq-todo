//! The settings page: every choice the app persists, in the window the app already has.
//!
//! It is a surface of the main view, not a second window: the rail keeps its place, the gear lights
//! up while it is open, and Escape (or any view in the rail) returns to the list. The page never
//! owns a copy of the settings; it reads `Config` on every render and writes each change straight
//! back through the app, so what the page shows cannot drift from what is saved.

use gpui::{
    AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, prelude::*, px, rgb,
};
use gpui_component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::Input,
};
use logseq_todo::config::{Density, Theme};
use logseq_todo::mcp;

use super::super::TodoApp;
use crate::locale::Locale;
use crate::ui::appearance::home_path;
use crate::ui::theme::{Palette, Tokens, mix, mixed_color};
use crate::ui::widgets::glyph;
use crate::update::VERSION;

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
                    .px(px(12.))
                    .bg(mix(p.canvas, p.rail, 0.2))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .text_size(Tokens::TEXT_BODY_MEDIUM)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.ink))
                    .child(self.locale.text(title)),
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
        self.settings_row_with(label, hint.map(|hint| hint.into_any_element()), control, p)
    }

    /// The same row with a hint that is more than text, such as a path.
    fn settings_row_with(
        &self,
        label: impl IntoElement,
        hint: Option<AnyElement>,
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

    pub(super) fn settings_page(
        &self,
        p: Palette,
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

        let automatic = config.automatic_updates;
        let updates_toggle = Button::new("settings-automatic-updates")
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
            }));
        let check = Button::new("settings-check-updates")
            .small()
            .ghost()
            .label(lang.text("check-for-updates"))
            .on_click(cx.listener(|app, _, _window, cx| app.check_for_updates(true, cx)));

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
        // The graph the window has open is the one to name here: the startup graph is a second
        // fact, not a substitute for it.
        let open_graph = self.root.as_deref().or(self.opening.as_deref());
        let open_hint = match open_graph {
            Some(path) => div()
                .debug_selector(|| "settings-graph-open".into())
                .truncate()
                .child(home_path(path))
                .into_any_element(),
            None => div()
                .debug_selector(|| "settings-graph-none".into())
                .child(lang.text("settings-graph-none"))
                .into_any_element(),
        };
        let pinned = config.default_graph.as_deref();
        let startup_hint = match pinned {
            Some(path) => div()
                .debug_selector(|| "settings-graph-pinned".into())
                .truncate()
                .child(home_path(path))
                .into_any_element(),
            None => div()
                .debug_selector(|| "settings-graph-startup-last".into())
                .child(lang.text("settings-graph-startup-last"))
                .into_any_element(),
        };
        let pin = Button::new("settings-graph-pin")
            .debug_selector(|| "settings-graph-pin".into())
            .small()
            .ghost()
            .disabled(self.root.is_none() || self.root.as_deref() == pinned)
            .label(lang.text("settings-graph-pin"))
            .on_click(cx.listener(|app, _, _window, cx| app.pin_default_graph(cx)));
        let clear_graph = Button::new("settings-graph-clear")
            .small()
            .ghost()
            .disabled(pinned.is_none())
            .label(lang.text("settings-graph-clear"))
            .on_click(cx.listener(|app, _, _window, cx| app.clear_default_graph(cx)));
        let rescan = Button::new("settings-rescan-graph")
            .debug_selector(|| "settings-rescan-graph".into())
            .small()
            .ghost()
            .label(lang.text("settings-graph-rescan"))
            .on_click(cx.listener(|app, _, _window, cx| app.update_graph(None, cx)));

        let mcp_enabled = config.mcp.enabled;
        let endpoint = mcp::endpoint_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| text.lines().next().map(str::to_owned))
            .unwrap_or_else(|| lang.text("mcp-not-listening"));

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
            ],
            p,
        );
        let release_notes = Button::new("settings-release-notes")
            .debug_selector(|| "settings-release-notes".into())
            .small()
            .ghost()
            .text_color(rgb(p.blue))
            .label(lang.text("release-notes"))
            .on_click(cx.listener(|app, _, window, cx| app.open_release_notes(window, cx)));
        let mut update_rows = vec![
            self.settings_row(
                lang.text("automatic-update-checks"),
                Some(lang.text("settings-updates-hint")),
                div()
                    .debug_selector(|| "settings-update-actions".into())
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(updates_toggle)
                    .child(check),
                p,
            ),
        ];
        // The check is started from this page, so its answer is said here: the banner the list
        // shows would otherwise be waiting on a page the person has already left.
        if let Some(notice) = self.update_notice(p, cx) {
            update_rows.push(
                div()
                    .debug_selector(|| "settings-update-notice".into())
                    .px(px(12.))
                    .pb_2()
                    .child(notice),
            );
        }
        update_rows.push(self.settings_row(
            format!("Logseq Todo {VERSION}"),
            Some(lang.text("release-notes-hint")),
            release_notes,
            p,
        ));
        let behaviour = self.settings_section("settings-updates", update_rows, p);
        let graph = self.settings_section(
            "settings-graph",
            vec![
                self.settings_row_with(
                    lang.text("settings-graph-open"),
                    Some(open_hint),
                    rescan,
                    p,
                ),
                self.settings_row_with(
                    lang.text("settings-graph-startup"),
                    Some(startup_hint),
                    div()
                        .debug_selector(|| "settings-graph-actions".into())
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(pin)
                        .child(clear_graph),
                    p,
                ),
            ],
            p,
        );
        let mcp_rows = vec![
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
            self.settings_row(
                lang.text("settings-mcp-port"),
                Some(lang.text("settings-mcp-port-hint")),
                div().w(px(110.)).child(Input::new(&self.mcp_port).small()),
                p,
            ),
            self.settings_row(
                lang.text("settings-mcp-token"),
                Some(lang.text("settings-mcp-token-hint")),
                div().w(px(170.)).child(Input::new(&self.mcp_token).small()),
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
        ];
        let mcp_section = self.settings_section("settings-mcp", mcp_rows, p);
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
                                .child(appearance)
                                .child(behaviour)
                                .child(cards)
                                .child(graph)
                                .child(mcp_section)
                                .child(about),
                        ),
                    ),
            )
    }

    /// The port field: a keystroke that is not a port leaves the saved setting alone.
    pub(in crate::ui) fn set_mcp_port(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(port) = port_from(value) else {
            return;
        };
        self.save_config(|config| config.mcp.port = port, "error-save-settings");
        self.restart_mcp(cx);
    }

    pub(in crate::ui) fn set_mcp_token(&mut self, value: &str, cx: &mut Context<Self>) {
        let trimmed = value.trim();
        let token = (!trimmed.is_empty()).then(|| trimmed.to_owned());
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

#[cfg(test)]
mod tests {
    use super::port_from;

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
}
