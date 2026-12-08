//! The settings window: every choice the app persists, in one place.
//!
//! The view never owns a copy of the settings. It reads the app's `Config` on every render and
//! writes each change straight back through the app, so the two windows cannot drift apart.

use gpui::{
    App, AppContext as _, Bounds, Context, Div, Entity, FontWeight, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, Subscription,
    WeakEntity, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use logseq_todo::config::{Config, Density, Theme};
use logseq_todo::mcp;

use super::{TodoApp, release_notes_window::Selection};
use crate::locale::Locale;
use crate::ui::theme::Palette;

/// Open the settings window.
pub(super) fn open(app: &WeakEntity<TodoApp>, locale: Locale, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(660.), px(620.)), cx);
    let app = app.clone();
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(540.), px(440.))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(locale.text("settings").into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |window, cx| {
            let view = cx.new(|cx| SettingsView::new(app, locale, window, cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        },
    );
    // Opening is asynchronous; dropping the task before it finishes cancels the request.
    opened.detach_and_log_err(cx);
}

pub(super) struct SettingsView {
    app: WeakEntity<TodoApp>,
    locale: Locale,
    port: Entity<InputState>,
    token: Entity<InputState>,
    _port: Subscription,
    _token: Subscription,
}

impl SettingsView {
    pub(super) fn new(
        app: WeakEntity<TodoApp>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = app
            .read_with(cx, |app, _| app.config.clone())
            .unwrap_or_default();
        let port = cx
            .new(|cx| InputState::new(window, cx).placeholder(locale.text("mcp-port-placeholder")));
        let token = cx.new(|cx| {
            InputState::new(window, cx).placeholder(locale.text("mcp-token-placeholder"))
        });
        let port_value = config
            .mcp
            .port
            .map(|port| port.to_string())
            .unwrap_or_default();
        let token_value = config.mcp.token.clone().unwrap_or_default();
        port.update(cx, |state, cx| state.set_value(port_value, window, cx));
        token.update(cx, |state, cx| state.set_value(token_value, window, cx));

        let _port = cx.subscribe(&port, |view, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                view.set_port(&value, cx);
            }
        });
        let _token = cx.subscribe(&token, |view, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                view.set_token(&value, cx);
            }
        });
        Self {
            app,
            locale,
            port,
            token,
            _port,
            _token,
        }
    }

    /// Run `f` against the app and repaint this window, which nothing else would trigger.
    fn change(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut TodoApp, &mut Context<TodoApp>),
    ) {
        self.app.update(cx, f).ok();
        cx.notify();
    }

    fn set_port(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(port) = port_from(value) else {
            return;
        };
        self.change(cx, move |app, cx| {
            app.save_config(|config| config.mcp.port = port, "error-save-settings");
            app.restart_mcp(cx);
        });
    }

    fn set_token(&mut self, value: &str, cx: &mut Context<Self>) {
        let trimmed = value.trim();
        let token = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        self.change(cx, move |app, cx| {
            app.save_config(
                |config| config.mcp.token = token.clone(),
                "error-save-settings",
            );
            app.restart_mcp(cx);
        });
    }

    fn heading(&self, p: Palette, locale: Locale) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.ink))
                    .child(locale.text("settings")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(locale.text("settings-subtitle")),
            )
    }

    fn title(&self, key: &str, locale: Locale, p: Palette) -> impl IntoElement {
        div()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(p.ink))
            .child(locale.text(key))
    }

    fn label(&self, p: Palette, text: String, hint: Option<String>) -> Div {
        let mut label = div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_w_0()
            .child(div().text_sm().text_color(rgb(p.ink)).child(text));
        if let Some(hint) = hint {
            label = label.child(div().text_xs().text_color(rgb(p.muted)).child(hint));
        }
        label
    }

    fn separator(&self, p: Palette) -> Div {
        div().h(px(1.)).bg(rgb(p.line))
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

/// What a choice does when it is picked.
type OnPick = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// One choice in a row of mutually exclusive ones.
struct Choice {
    key: &'static str,
    chosen: bool,
    label: SharedString,
    on_click: OnPick,
}

impl SettingsView {
    fn choices(&self, id: &'static str, options: Vec<Choice>, p: Palette) -> impl IntoElement {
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
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if choice.chosen { p.blue } else { p.line }))
                    .bg(rgb(if choice.chosen { p.selected } else { p.canvas }))
                    .text_sm()
                    .text_color(rgb(if choice.chosen { p.blue_ink } else { p.ink }))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| (choice.on_click)(window, cx))
                    .child(choice.label)
            }))
    }

    fn appearance(&self, config: &Config, p: Palette, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let options = [Theme::Light, Theme::Dark, Theme::System]
            .into_iter()
            .map(|value| {
                let app = self.app.clone();
                let this = cx.entity().downgrade();
                Choice {
                    key: match value {
                        Theme::Light => "light",
                        Theme::Dark => "dark",
                        Theme::System => "system",
                    },
                    chosen: config.theme == value,
                    label: SharedString::from(locale.text(match value {
                        Theme::Light => "settings-theme-light",
                        Theme::Dark => "settings-theme-dark",
                        Theme::System => "settings-theme-system",
                    })),
                    on_click: Box::new(move |window, cx| {
                        app.update(cx, |todo, cx| todo.set_theme(value, window, cx))
                            .ok();
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }),
                }
            })
            .collect();

        let density_options = [Density::Comfortable, Density::Compact]
            .into_iter()
            .map(|value| {
                let app = self.app.clone();
                let this = cx.entity().downgrade();
                Choice {
                    key: match value {
                        Density::Comfortable => "comfortable",
                        Density::Compact => "compact",
                    },
                    chosen: config.density == value,
                    label: SharedString::from(locale.text(match value {
                        Density::Comfortable => "comfortable",
                        Density::Compact => "compact",
                    })),
                    on_click: Box::new(move |_window, cx| {
                        app.update(cx, |todo, cx| todo.set_density(value, cx)).ok();
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }),
                }
            })
            .collect();

        let current = config.language.as_deref();
        let language_options = Locale::available()
            .map(|value| {
                let app = self.app.clone();
                let this = cx.entity().downgrade();
                Choice {
                    key: value.code(),
                    chosen: current.is_some_and(|code| code.eq_ignore_ascii_case(value.code())),
                    label: SharedString::from(value.text("language-name")),
                    on_click: Box::new(move |window, cx| {
                        app.update(cx, |todo, cx| todo.switch_language(value, window, cx))
                            .ok();
                        this.update(cx, |view, cx| {
                            view.locale = value;
                            cx.notify();
                        })
                        .ok();
                    }),
                }
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.title("settings-appearance", locale, p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(p, locale.text("settings-theme"), None))
                    .child(self.choices("settings-theme", options, p)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(p, locale.text("settings-density"), None))
                    .child(self.choices("settings-density", density_options, p)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(p, locale.text("settings-language"), None))
                    .child(self.choices("settings-language", language_options, p)),
            )
    }

    fn behaviour(&self, config: &Config, p: Palette, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let automatic = config.automatic_updates;

        let app = self.app.clone();
        let this = cx.entity().downgrade();
        let toggle = Button::new("settings-automatic-updates")
            .small()
            .when(automatic, |button| button.primary())
            .when(!automatic, |button| button.ghost())
            .label(locale.text(if automatic {
                "settings-on"
            } else {
                "settings-off"
            }))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.toggle_automatic_updates(cx))
                    .ok();
                this.update(cx, |_, cx| cx.notify()).ok();
            });

        let app = self.app.clone();
        let check = Button::new("settings-check-updates")
            .small()
            .ghost()
            .label(locale.text("check-for-updates"))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.check_for_updates(true, cx))
                    .ok();
            });

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.title("settings-updates", locale, p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(
                        p,
                        locale.text("automatic-update-checks"),
                        Some(locale.text("settings-updates-hint")),
                    ))
                    .child(
                        div()
                            .debug_selector(|| "settings-update-actions".into())
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(toggle)
                            .child(check),
                    ),
            )
    }

    fn graph(&self, config: &Config, p: Palette, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let current = config
            .default_graph
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| locale.text("settings-graph-none"));

        let app = self.app.clone();
        let this = cx.entity().downgrade();
        let pick = Button::new("settings-default-graph")
            .small()
            .ghost()
            .label(locale.text("settings-graph-choose"))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.choose_default_graph(cx))
                    .ok();
                this.update(cx, |_, cx| cx.notify()).ok();
            });

        let app = self.app.clone();
        let rescan = Button::new("settings-rescan-graph")
            .debug_selector(|| "settings-rescan-graph".into())
            .small()
            .ghost()
            .label(locale.text("settings-graph-rescan"))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.update_graph(None, cx)).ok();
            });

        let app = self.app.clone();
        let this = cx.entity().downgrade();
        let clear = Button::new("settings-default-graph-clear")
            .small()
            .ghost()
            .label(locale.text("settings-graph-clear"))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.clear_default_graph(cx)).ok();
                this.update(cx, |_, cx| cx.notify()).ok();
            });

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.title("settings-graph", locale, p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(p, current, Some(locale.text("settings-graph-hint"))))
                    .child(
                        div()
                            .debug_selector(|| "settings-graph-actions".into())
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(pick)
                            .child(clear)
                            .child(rescan),
                    ),
            )
    }

    fn mcp(&self, config: &Config, p: Palette, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let enabled = config.mcp.enabled;
        let app = self.app.clone();
        let this = cx.entity().downgrade();
        let toggle = Button::new("settings-mcp-enabled")
            .small()
            .when(enabled, |button| button.primary())
            .when(!enabled, |button| button.ghost())
            .label(locale.text(if enabled {
                "settings-on"
            } else {
                "settings-off"
            }))
            .on_click(move |_, _window, cx| {
                app.update(cx, |todo, cx| todo.toggle_mcp(cx)).ok();
                this.update(cx, |_, cx| cx.notify()).ok();
            });

        // The file's first line is the address; what follows is a per-launch credential, which
        // says nothing a reader of this window needs.
        let endpoint = mcp::endpoint_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| text.lines().next().map(str::to_owned))
            .unwrap_or_else(|| locale.text("mcp-not-listening"));

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.title("settings-mcp", locale, p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(
                        p,
                        locale.text("settings-mcp-enabled"),
                        Some(locale.text("settings-mcp-hint")),
                    ))
                    .child(
                        div()
                            .debug_selector(|| "settings-mcp-enabled".into())
                            .child(toggle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(
                        p,
                        locale.text("settings-mcp-port"),
                        Some(locale.text("settings-mcp-port-hint")),
                    ))
                    .child(div().w(px(220.)).child(Input::new(&self.port).small())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.label(
                        p,
                        locale.text("settings-mcp-token"),
                        Some(locale.text("settings-mcp-token-hint")),
                    ))
                    .child(div().w(px(220.)).child(Input::new(&self.token).small())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(locale.text("settings-mcp-current")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(SharedString::from(endpoint)),
                    ),
            )
    }

    fn about(&self, p: Palette, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.title("settings-about", self.locale, p))
            .child(
                div()
                    .debug_selector(|| "settings-version".into())
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(p.ink))
                    .child(SharedString::from(format!(
                        "Logseq Todo {}",
                        env!("CARGO_PKG_VERSION")
                    )))
                    .child(
                        Button::new("settings-release-notes")
                            .small()
                            .ghost()
                            .debug_selector(|| "settings-release-notes".into())
                            .label(self.locale.text("view-release-notes"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.app
                                    .update(cx, |app, cx| {
                                        app.open_release_notes(Selection::Current, cx)
                                    })
                                    .ok();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(SharedString::from(
                        "https://github.com/xiaolutech/logseq-todo",
                    )),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(gpui_component::Theme::global(cx).is_dark());
        let config = self
            .app
            .read_with(cx, |app, _| app.config.clone())
            .unwrap_or_default();
        div()
            .id("settings-window")
            .debug_selector(|| "settings-window".into())
            .size_full()
            .bg(rgb(p.canvas))
            .p_6()
            .flex()
            .flex_col()
            .gap_5()
            .overflow_y_scroll()
            .child(self.heading(p, self.locale))
            .child(self.appearance(&config, p, cx))
            .child(self.separator(p))
            .child(self.behaviour(&config, p, cx))
            .child(self.separator(p))
            .child(self.graph(&config, p, cx))
            .child(self.separator(p))
            .child(self.mcp(&config, p, cx))
            .child(self.separator(p))
            .child(self.about(p, cx))
    }
}

impl TodoApp {
    pub(super) fn open_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // The menu runs this inside this view's own update, which leases the entity. A window built
        // here would read it again from `SettingsView::new` and panic, so opening waits one turn.
        let app = cx.weak_entity();
        let locale = self.locale;
        cx.defer(move |cx| open(&app, locale, cx));
    }

    /// The graph opened at startup, ahead of the one opened last.
    pub(super) fn choose_default_graph(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.locale.text("settings-graph-choose").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && let Some(path) = paths.first()
            {
                this.update(cx, |app, cx| {
                    let picked = path.clone();
                    app.save_config(
                        |config| config.default_graph = Some(picked.clone()),
                        "error-save-settings",
                    );
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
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
