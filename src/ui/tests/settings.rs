//! The settings page: what it offers, that a choice reaches the app, and that it is a page of the
//! window rather than a second window.

use super::*;

/// A window with its app, settings open. There is one window: the page has no window of its own.
fn settings_page(cx: &mut gpui::TestAppContext) -> (Entity<TodoApp>, gpui::VisualTestContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    (app, window)
}

#[gpui::test]
fn the_settings_page_shows_every_persisted_choice(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = settings_page(cx);

    assert!(window.debug_bounds("settings-page").is_some());
    for id in [
        "settings-theme-light",
        "settings-theme-dark",
        "settings-theme-system",
        "settings-density-comfortable",
        "settings-density-compact",
        "settings-language-en",
        "settings-due-soon",
        "settings-upcoming",
        "settings-mcp-enabled",
        "settings-update-actions",
        "settings-graph-startup",
        "settings-graph-startup-value",
        "settings-rescan-graph",
        "settings-telemetry-toggle",
        "settings-telemetry-upload",
        "settings-version",
    ] {
        assert!(
            window.debug_bounds(id).is_some(),
            "{id} is missing from the settings page"
        );
    }
}

#[gpui::test]
fn diagnostics_can_be_turned_off_and_uploaded_manually(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);
    window.simulate_resize(gpui::size(px(1200.), px(1600.)));
    window.run_until_parked();

    let toggle = window.debug_bounds("settings-telemetry-toggle").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(!app.read(cx).config.telemetry);
        assert!(!logseq_todo::telemetry::enabled());
    });

    let upload = window.debug_bounds("settings-telemetry-upload").unwrap();
    window.simulate_click(upload.center(), gpui::Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("settings-telemetry-status").is_some(),
        "the manual upload reports its result even with automatic sending off"
    );
    let toggle = window.debug_bounds("settings-telemetry-toggle").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(app.read(cx).config.telemetry);
        assert!(logseq_todo::telemetry::enabled());
    });
}

#[gpui::test]
fn choosing_a_theme_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let dark = window.debug_bounds("settings-theme-dark").unwrap();
    window.simulate_click(dark.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.theme, Theme::Dark);
        assert!(app.read(cx).dark);
    });
}

#[gpui::test]
fn choosing_a_density_writes_it_into_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let compact = window.debug_bounds("settings-density-compact").unwrap();
    window.simulate_click(compact.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.density, Density::Compact);
        assert!(app.read(cx).compact);
    });
}

#[gpui::test]
fn switching_mcp_off_reaches_the_app_config(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let toggle = window.debug_bounds("settings-mcp-enabled").unwrap();
    window.simulate_click(toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).config.mcp.enabled));
}

#[gpui::test]
fn mcp_connection_details_are_collapsed_and_the_token_is_masked(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, size};

    let (app, mut window) = settings_page(cx);
    window.simulate_resize(size(px(1120.), px(1400.)));
    let advanced = window.debug_bounds("settings-mcp-advanced").unwrap();
    let fields = [
        "settings-mcp-port",
        "settings-mcp-token",
        "settings-mcp-command",
        "settings-mcp-arguments",
    ];
    for id in fields {
        assert!(window.debug_bounds(id).is_none());
    }

    window.simulate_click(advanced.center(), Modifiers::default());
    for id in fields {
        assert!(window.debug_bounds(id).is_some());
    }
    window.update(|window, cx| {
        let token = app.read(cx).mcp_token.clone();
        assert!(token.read(cx).presentation().is_masked());
        token.update(cx, |state, cx| state.set_masked(false, window, cx));
    });

    window.simulate_click(advanced.center(), Modifiers::default());
    for id in fields {
        assert!(window.debug_bounds(id).is_none());
    }
    window.simulate_click(advanced.center(), Modifiers::default());
    window.update(|_, cx| {
        assert!(app.read(cx).mcp_token.read(cx).presentation().is_masked());
    });
}

#[gpui::test]
fn the_gear_opens_the_page_without_opening_a_window(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });

    let gear = window.debug_bounds("settings").expect("the gear");
    window.simulate_click(gear.center(), gpui::Modifiers::default());
    window.run_until_parked();

    assert_eq!(cx.windows().len(), 1, "settings is a page, not a window");
    window.update(|_, cx| assert!(app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_some());

    // The same control closes it again.
    let gear = window.debug_bounds("settings").expect("the gear");
    window.simulate_click(gear.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
}

#[gpui::test]
fn escape_returns_to_the_list(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    window.simulate_keystrokes("escape");
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
    assert!(
        window.debug_bounds("task-list-viewport").is_some(),
        "the list is back"
    );
}

#[gpui::test]
fn a_view_in_the_rail_leaves_the_settings_page(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    let today = window.debug_bounds("Today").expect("the Today view");
    window.simulate_click(today.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(!app.read(cx).surface.is_some()));
    assert!(window.debug_bounds("settings-page").is_none());
}

#[gpui::test]
fn waiting_setting_adds_a_view_below_today_and_restores_today_when_disabled(
    cx: &mut gpui::TestAppContext,
) {
    let (_graph, app, mut window) = open_rooted_graph(
        cx,
        "- WAITING No date\n- WAITING Distant\n  SCHEDULED: <2030-01-01 Tue>\n- DOING Not waiting\n",
    );
    let click = |window: &mut gpui::VisualTestContext, selector| {
        let target = window.debug_bounds(selector).unwrap();
        window.simulate_click(target.center(), gpui::Modifiers::default());
        window.run_until_parked();
    };
    let open_settings = |window: &mut gpui::VisualTestContext| {
        window.update(|window, cx| app.update(cx, |app, cx| app.open_settings(window, cx)));
        window.run_until_parked();
    };
    assert!(window.debug_bounds("Waiting").is_none());
    open_settings(&mut window);
    click(&mut window, "settings-show-waiting");
    let today = window.debug_bounds("Today").unwrap();
    let waiting = window.debug_bounds("Waiting").unwrap();
    let upcoming = window.debug_bounds("Upcoming").unwrap();
    assert!(today.top() < waiting.top() && waiting.top() < upcoming.top());
    click(&mut window, "Waiting");
    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(app.view, View::Waiting);
        assert_eq!(app.view_count(View::Waiting), 2);
        assert_eq!(
            app.groups()
                .iter()
                .map(|(_, indices)| indices.len())
                .sum::<usize>(),
            2
        );
    });
    open_settings(&mut window);
    click(&mut window, "settings-show-waiting");
    assert!(window.debug_bounds("Waiting").is_none());
    window.simulate_keystrokes("escape");
    window.update(|_, cx| assert_eq!(app.read(cx).view, View::Today));
}

#[gpui::test]
fn workflow_setting_reads_and_writes_the_open_graph_config(cx: &mut gpui::TestAppContext) {
    use crate::ui::{watch::FileChanges, workflow::Workflow};

    let (graph, app, mut window) = open_rooted_graph(cx, "- TODO Task\n");
    let config_dir = graph.path().join("graph/logseq");
    std::fs::create_dir(&config_dir).unwrap();
    let config = config_dir.join("config.edn");
    std::fs::write(&config, "{:preferred-workflow :todo}").unwrap();
    window.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.refresh(FileChanges::everything(), cx);
            app.open_settings(window, cx);
        })
    });
    window.run_until_parked();
    window.update(|_, cx| assert!(app.read(cx).workflow == Workflow::Todo));
    let now = window.debug_bounds("settings-workflow-now").unwrap();
    window.simulate_click(now.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| assert!(app.read(cx).workflow == Workflow::Now));
    assert_eq!(
        std::fs::read_to_string(config).unwrap(),
        "{:preferred-workflow :now}"
    );
}

#[gpui::test]
fn a_failed_write_is_said_on_the_page_and_can_be_dismissed(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = settings_page(cx);

    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.error = Some("Could not save settings: the folder is read-only".to_owned());
            cx.notify();
        });
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-error").is_some(),
        "a write that failed is invisible on the page that caused it"
    );
    // The running app keeps the new value; only the message says the file did not take it.
    assert!(window.debug_bounds("settings-theme-dark").is_some());

    let dismiss = window.debug_bounds("dismiss-settings-error").unwrap();
    window.simulate_click(dismiss.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| assert!(app.read(cx).error.is_none()));
    assert!(window.debug_bounds("settings-error").is_none());
}

/// The graph the window is looking at belongs to the section, not to a row: the band names it and
/// keeps the rescan beside it, so the only row below is the startup choice.
#[gpui::test]
fn the_graph_band_names_the_open_graph(cx: &mut gpui::TestAppContext) {
    let (_graph, app, mut window) = open_graph(cx, &durable_page("alpha"));
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-graph-current").is_some(),
        "the open graph is not named in the section band"
    );
    assert!(
        window.debug_bounds("settings-graph-none").is_none(),
        "the band still says no graph is open"
    );
    assert!(
        window.debug_bounds("settings-graph-startup").is_some(),
        "the startup row is gone"
    );
}

/// The startup row holds one value with its state, and one control: follow the last graph opened
/// until the open graph is pinned, then stop pinning it.
#[gpui::test]
fn the_startup_row_follows_the_last_graph_until_it_is_pinned(cx: &mut gpui::TestAppContext) {
    let (_graph, app, mut window) = open_graph(cx, &durable_page("alpha"));
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();

    assert!(
        window.debug_bounds("settings-graph-follow").is_some(),
        "nothing is pinned, so startup follows the last graph opened"
    );
    assert!(window.debug_bounds("settings-graph-pinned").is_none());

    let pin = window.debug_bounds("settings-graph-pin").unwrap();
    window.simulate_click(pin.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(
            app.config.default_graph.as_deref(),
            app.root.as_deref(),
            "the pin is the graph the window has open"
        );
    });
    assert!(
        window.debug_bounds("settings-graph-pinned").is_some(),
        "the row does not say the graph is pinned"
    );
    assert!(window.debug_bounds("settings-graph-follow").is_none());

    let unpin = window.debug_bounds("settings-graph-pin").unwrap();
    window.simulate_click(unpin.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        assert!(
            app.read(cx).config.default_graph.is_none(),
            "unpinning leaves the startup graph open to whatever was opened last"
        );
    });
    assert!(window.debug_bounds("settings-graph-follow").is_some());
    assert!(window.debug_bounds("settings-graph-pinned").is_none());
}

/// A check started on the settings page is answered in the row that asked; the list's banner is
/// behind the page, and a banner under the row would push the page's height around.
#[gpui::test]
fn the_check_answer_stays_in_the_update_row(cx: &mut gpui::TestAppContext) {
    use crate::ui::updates::Status;
    use crate::update::Release;

    let (app, mut window) = settings_page(cx);
    assert!(
        window.debug_bounds("settings-update-notice").is_none(),
        "the page grew an update banner again"
    );

    let cases = [
        (Status::Checking(true), "settings-update-status-checking"),
        (Status::Current, "settings-update-status-current"),
        (Status::CheckFailed, "settings-update-status-failed"),
        (
            Status::Available(Release::with_notes_for_test(None), true),
            "settings-update-status-available",
        ),
    ];
    for (status, selector) in cases {
        window.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.updates.status = status;
                cx.notify();
            });
        });
        window.run_until_parked();

        assert!(
            window.debug_bounds(selector).is_some(),
            "the row does not say {selector}"
        );
        assert!(
            window.debug_bounds("settings-update-notice").is_none(),
            "the answer to a check is in a banner instead of the row"
        );
        assert!(
            window.debug_bounds("settings-update-actions").is_some(),
            "the answer left the row"
        );
    }
}

/// The row's sentence and button name the step the platform actually takes. Windows quits the app
/// and lets the staged Inno Setup installer run, so it must not borrow macOS's "Update installed"
/// and "Restart"; the row reads these words from the catalogs.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn the_update_row_names_the_install_step_of_each_platform() {
    use crate::ui::updates::{restart_action, restart_copy};

    // Windows: ready, blocked by an edit in progress, and an installer that would not launch.
    assert_eq!(
        restart_copy(true, false, true),
        "update-windows-ready-short"
    );
    assert_eq!(
        restart_copy(true, false, false),
        "update-windows-finish-editing-short"
    );
    assert_eq!(
        restart_copy(true, true, true),
        "update-windows-launch-failed-short"
    );
    assert_eq!(
        restart_copy(true, true, false),
        "update-windows-launch-failed-short"
    );
    assert_eq!(restart_action(true), "update-windows-launch");

    // macOS keeps the wording it had.
    assert_eq!(restart_copy(false, false, true), "update-installed-short");
    assert_eq!(restart_copy(false, false, false), "update-installed-short");
    assert_eq!(
        restart_copy(false, true, true),
        "update-restart-failed-short"
    );
    assert_eq!(restart_action(false), "update-restart");

    // The keys are messages, not fallbacks to the bare key.
    let english = Locale::available()
        .find(|locale| locale.code() == "en")
        .expect("the English catalog");
    for key in [
        "update-windows-ready-short",
        "update-windows-finish-editing-short",
        "update-windows-launch-failed-short",
    ] {
        assert_ne!(
            english.text(key),
            key,
            "{key} is not in the English catalog"
        );
    }
}

#[gpui::test]
fn the_view_windows_come_from_the_settings(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_component::init);
    let (_graph, mut store) = graph(concat!(
        "- TODO four days out\n  SCHEDULED: <2026-12-05 Sat>\n",
        "- TODO six days out\n  SCHEDULED: <2026-12-07 Mon>\n",
    ));
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    let config = Config {
        due_soon_days: 5,
        upcoming_days: 30,
        ..Config::default()
    };
    let (app, mut window) = window_view(cx, |window, cx| {
        let mut app = TodoApp::with_config(
            Locale::resolve(None),
            fixture_clock,
            config,
            None,
            window,
            cx,
        );
        app.store = Some(store);
        app.tasks = tasks;
        app
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(app.horizon(), Horizon::new(5, 30));
        assert_eq!(
            app.view_count(View::Today),
            1,
            "today looks five days ahead, so the sixth is not in it"
        );
        assert_eq!(
            app.view_count(View::Upcoming),
            2,
            "upcoming covers the month both tasks fall in"
        );
        assert_eq!(
            app.groups()
                .into_iter()
                .map(|(group, tasks)| (group, app.tasks[tasks[0]].title.as_str()))
                .collect::<Vec<_>>(),
            [(Group::DueSoon, "four days out")]
        );
    });
}

#[gpui::test]
fn mcp_port_and_token_save_on_commit_and_show_validation_errors(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, size};

    let (app, mut window) = settings_page(cx);
    window.update(|window, _| window.activate_window());
    window.simulate_resize(size(px(1120.), px(1400.)));
    let advanced = window.debug_bounds("settings-mcp-advanced").unwrap();
    window.simulate_click(advanced.center(), Modifiers::default());
    window.run_until_parked();

    let port = window.debug_bounds("settings-mcp-port").unwrap();
    window.simulate_click(port.center(), Modifiers::default());
    window.simulate_keystrokes("4 2 0 0 0");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            app.read(cx).config.mcp.port,
            None,
            "typing a port must not save before Enter or blur"
        );
    });

    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.mcp.port, Some(42000));
    });
    assert!(window.debug_bounds("settings-mcp-port-error").is_none());

    window.simulate_keystrokes("9 9");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            app.read(cx).config.mcp.port,
            Some(42000),
            "an out-of-range port keeps the saved value"
        );
        assert!(
            app.read(cx).mcp_port_error.is_some(),
            "an out-of-range port records a validation error"
        );
    });
    assert!(window.debug_bounds("settings-mcp-port-error").is_some());

    window.simulate_keystrokes("backspace");
    window.run_until_parked();
    assert!(
        window.debug_bounds("settings-mcp-port-error").is_none(),
        "editing clears the validation error"
    );

    window.update(|window, cx| {
        let port = app.read(cx).mcp_port.clone();
        port.update(cx, |state, cx| state.set_value("43000", window, cx));
    });
    let due_soon = window.debug_bounds("settings-due-soon").unwrap();
    window.simulate_click(
        gpui::point(due_soon.left() + px(16.), due_soon.center().y),
        Modifiers::default(),
    );
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            app.read(cx).config.mcp.port,
            Some(43000),
            "blurring the port field commits the valid value"
        );
    });

    window.update(|window, cx| {
        use gpui::Focusable as _;
        app.read(cx)
            .mcp_token
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
    });
    window.simulate_keystrokes("a b c");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            app.read(cx).config.mcp.token,
            None,
            "typing a token must not save before Enter or blur"
        );
    });
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.mcp.token.as_deref(), Some("abc"));
    });

    window.update(|window, cx| {
        let input = app.read(cx).mcp_token.clone();
        input.update(cx, |state, cx| state.set_value("bad token", window, cx));
    });
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            app.read(cx).config.mcp.token.as_deref(),
            Some("abc"),
            "an invalid token keeps the saved value"
        );
    });
    assert!(window.debug_bounds("settings-mcp-token-error").is_some());
}
