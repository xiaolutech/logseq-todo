use super::*;

fn tab_to_button(window: &mut gpui::VisualTestContext, id: &'static str) {
    for _ in 0..32 {
        let focused = window.update(|window, _| {
            gpui_base::test_support::find(window, &[], &id.into())
                .expect("button is painted")
                .focused()
                == Some(true)
        });
        if focused {
            return;
        }
        window.simulate_keystrokes("tab");
    }
    panic!("button {id:?} was not reachable by keyboard");
}

#[gpui::test]
fn row_planning_calendar_can_pick_a_date_with_the_keyboard(cx: &mut gpui::TestAppContext) {
    let (graph, _view, mut window) =
        open_rooted_graph(cx, "- TODO Keyboard task\n  SCHEDULED: <2026-12-01 Tue>\n");
    tab_to_button(&mut window, "scheduled");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(window.debug_bounds("row-planning-menu").is_some());
    assert!(window.debug_bounds("task-planning-calendar").is_none());
    tab_to_button(&mut window, "pick-date");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(window.debug_bounds("task-planning-calendar").is_some());
    window.simulate_keystrokes("right right enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2026-12-03 Thu>"), "{page}");
}

#[gpui::test]
fn focused_calendar_buttons_activate_with_enter(cx: &mut gpui::TestAppContext) {
    let (graph, _view, mut window) =
        open_rooted_graph(cx, "- TODO Keyboard task\n  SCHEDULED: <2026-12-01 Tue>\n");
    tab_to_button(&mut window, "scheduled");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    tab_to_button(&mut window, "pick-date");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    tab_to_button(&mut window, "calendar-next-month");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(window.debug_bounds("task-planning-calendar").is_some());
    window.simulate_keystrokes("tab tab enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2027-01-02 Sat>"), "{page}");
}

#[gpui::test]
fn temporary_action_buttons_keep_shortcuts_working_after_keyboard_activation(
    cx: &mut gpui::TestAppContext,
) {
    for (action, id) in [
        ("undo", "undo"),
        ("copy-draft", "copy-draft"),
        ("dismiss-draft", "dismiss-draft"),
        ("refresh", "error-refresh"),
    ] {
        let (_tmp, view, mut window) =
            open_rooted_graph(cx, "- TODO Keyboard task\n  SCHEDULED: <2026-12-01 Tue>\n");
        if action == "undo" {
            window.simulate_keystrokes("j x");
        } else {
            window.update(|_, cx| {
                view.update(cx, |app, cx| {
                    if matches!(action, "copy-draft" | "dismiss-draft") {
                        app.recovered_drafts = vec![draft_for_first_task(app, "unsaved draft")];
                    } else {
                        app.error = Some("Refresh failed".to_owned());
                    }
                    cx.notify();
                });
            });
        }
        window.run_until_parked();
        tab_to_button(&mut window, id);
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        window.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        window.simulate_event(gpui::KeyUpEvent { keystroke });
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert_eq!(app.tasks[0].status, logseq_graph::domain::TaskMarker::Todo);
            assert_eq!(
                !app.recovered_drafts.is_empty(),
                action == "copy-draft",
                "after {action}"
            );
            assert!(app.error.is_none(), "after {action}: {:?}", app.error);
        });
        window.simulate_keystrokes("/");
        window.update(|window, cx| {
            assert!(view.read(cx).search_focused(window, cx), "after {action}");
        });
    }
}

#[gpui::test]
fn mcp_token_can_be_revealed_and_hidden_by_keyboard(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) = open_rooted_graph(cx, "- TODO Keyboard task\n");
    window.simulate_resize(gpui::size(px(1120.), px(1000.)));
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.open_settings(window, cx);
            app.set_mcp_advanced_open(true, window, cx);
        });
    });
    window.run_until_parked();
    tab_to_button(&mut window, "settings-mcp-reveal-token");

    for masked in [false, true] {
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        window.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        window.simulate_event(gpui::KeyUpEvent { keystroke });
        window.update(|_, cx| {
            assert_eq!(
                view.read(cx).mcp_token.read(cx).presentation().is_masked(),
                masked
            );
        });
    }
}

#[gpui::test]
fn clicking_copy_draft_keeps_the_draft_and_the_search_input_focused(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) = open_graph(cx, "- TODO Keyboard task\n");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.recovered_drafts = vec![draft_for_first_task(app, "unsaved draft")];
            app.focus_search(window, cx);
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    for copy in 1..=2 {
        let button = window.update(|window, _| {
            gpui_base::test_support::find(window, &[], &"copy-draft".into())
                .expect("the draft still offers copying")
                .bounds()
                .center()
        });
        window.simulate_click(button, gpui::Modifiers::default());
        window.run_until_parked();
        window.update(|window, cx| {
            let app = view.read(cx);
            assert_eq!(
                app.recovered_drafts
                    .first()
                    .map(|draft| draft.text.as_str()),
                Some("unsaved draft"),
                "copy {copy} leaves the draft in place"
            );
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("unsaved draft")
            );
            assert!(app.search_focused(window, cx));
        });
    }
}

#[gpui::test]
fn undo_does_not_expire_while_keyboard_focused(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) =
        open_rooted_graph(cx, "- TODO Keyboard task\n  SCHEDULED: <2026-12-01 Tue>\n");
    window.simulate_keystrokes("j x");
    window.run_until_parked();
    tab_to_button(&mut window, "undo");
    window
        .executor()
        .advance_clock(std::time::Duration::from_secs(6));
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(
            view.read(cx).undo.is_some(),
            "focused Undo must remain available"
        );
        assert_eq!(
            gpui_base::test_support::find(window, &[], &"undo".into())
                .unwrap()
                .focused(),
            Some(true)
        );
    });
    window.simulate_keystrokes("shift-tab");
    window
        .executor()
        .advance_clock(std::time::Duration::from_secs(6));
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).undo.is_none()));
}

#[gpui::test]
fn arrow_keys_move_selection_in_the_task_list(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) = open_rooted_graph(
        cx,
        "- TODO first\n  SCHEDULED: <2026-12-01 Tue>\n- TODO second\n  SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.run_until_parked();

    window.simulate_keystrokes("down");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected.as_ref(), Some(app.tasks[0].id()));
    });

    window.simulate_keystrokes("down");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected.as_ref(), Some(app.tasks[1].id()));
    });

    window.simulate_keystrokes("up");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected.as_ref(), Some(app.tasks[0].id()));
    });
}

fn tab_to_element(window: &mut gpui::VisualTestContext, id: &gpui::ElementId) {
    for _ in 0..64 {
        let focused = window.update(|window, _| {
            gpui_base::test_support::find(window, &[], id)
                .expect("element is painted")
                .focused()
                == Some(true)
        });
        if focused {
            return;
        }
        window.simulate_keystrokes("tab");
    }
    panic!("element {id:?} was not reachable by keyboard");
}

#[gpui::test]
fn outline_subtask_controls_are_reachable_by_keyboard(cx: &mut gpui::TestAppContext) {
    let (graph, _view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - TODO Child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    tab_to_element(
        &mut window,
        &gpui::ElementId::named_usize("outline-scheduled", 0),
    );
    assert!(
        window.debug_bounds("outline-row-actions-shield").is_none(),
        "keyboard focus reveals the outline controls"
    );
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(window.debug_bounds("row-planning-menu").is_some());
    assert!(
        window.debug_bounds("outline-row-actions-shield").is_none(),
        "the outline controls stay visible while their popover holds focus"
    );
    tab_to_button(&mut window, "tomorrow");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("    SCHEDULED: <2026-12-02 Wed>"), "{page}");
}
