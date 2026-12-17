//! The About page: what it offers and that it is a page of the window, not a second window.

use super::*;

/// A window with its app, the About page open.
fn about_page(cx: &mut gpui::TestAppContext) -> (Entity<TodoApp>, gpui::VisualTestContext) {
    cx.update(gpui_component::init);
    let locale = Locale::resolve(None);
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(locale, fixture_clock, Config::default(), None, window, cx)
    });
    window.update(|_, cx| {
        app.update(cx, |app, cx| app.open_page_from_menu(Surface::About, cx));
    });
    window.run_until_parked();
    (app, window)
}

#[gpui::test]
fn the_about_page_names_the_build_and_offers_the_history(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = about_page(cx);

    assert!(window.debug_bounds("about-page").is_some());
    assert!(window.debug_bounds("about-back").is_some());
    assert!(window.debug_bounds("about-release-notes").is_some());
}

#[gpui::test]
fn escaping_the_about_page_returns_to_the_list(cx: &mut gpui::TestAppContext) {
    let (app, mut window) = about_page(cx);

    window.simulate_keystrokes("escape");
    window.run_until_parked();

    window.update(|_, cx| assert!(app.read(cx).surface.is_none()));
    assert!(window.debug_bounds("about-page").is_none());
    assert!(window.debug_bounds("task-list-viewport").is_some());
}

#[gpui::test]
fn the_history_button_opens_the_release_notes(cx: &mut gpui::TestAppContext) {
    let (_app, mut window) = about_page(cx);

    let history = window
        .debug_bounds("about-release-notes")
        .expect("the history button");
    window.simulate_click(history.center(), gpui::Modifiers::default());
    window.run_until_parked();

    assert!(window.debug_bounds("release-notes-page").is_some());
}

#[gpui::test]
fn escaping_menu_opened_pages_works_when_task_search_had_focus(cx: &mut gpui::TestAppContext) {
    for (open, selector) in [
        (
            Box::new(crate::app_menu::OpenSettings) as Box<dyn gpui::Action>,
            "settings-page",
        ),
        (
            Box::new(crate::app_menu::OpenAbout) as Box<dyn gpui::Action>,
            "about-page",
        ),
    ] {
        let (_tmp, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
        window.simulate_keystrokes("/");
        window.run_until_parked();
        window.update(|window, cx| assert!(app.read(cx).search_focused(window, cx)));

        window.update(|_, cx| cx.dispatch_action(open.as_ref()));
        window.run_until_parked();
        assert!(window.debug_bounds(selector).is_some());

        window.simulate_keystrokes("escape");
        window.run_until_parked();
        window.update(|_, cx| assert!(app.read(cx).surface.is_none()));
        assert!(window.debug_bounds(selector).is_none());
        assert!(window.debug_bounds("task-list-viewport").is_some());
    }
}

#[gpui::test]
fn back_to_list_from_menu_about_closes_the_task_editor(cx: &mut gpui::TestAppContext) {
    let (_tmp, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|_, cx| assert!(app.read(cx).editor.is_some()));

    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::OpenAbout));
    window.run_until_parked();
    let back = window
        .debug_bounds("about-back")
        .expect("the back button on About");
    window.simulate_click(back.center(), gpui::Modifiers::default());
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.surface.is_none());
        assert!(app.editor.is_none());
    });
    assert!(window.debug_bounds("task-list-viewport").is_some());
}

#[gpui::test]
fn quitting_from_the_menu_saves_an_unsaved_task_draft_before_exiting(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    });

    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::Quit));
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("Book Friday train")
    );
}

#[gpui::test]
fn quitting_stays_open_with_the_draft_when_saving_fails(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
    });
    std::fs::write(
        page_path(&graph),
        "- DOING Book Tuesday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();

    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::Quit));
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(!app.quit_completed);
        assert!(!app.quit_after_save);
        let draft = app.recovered_drafts.first().expect("the draft is kept");
        assert_eq!(draft.text, "Book Friday train");
        assert_eq!(&draft.task, app.tasks[0].id());
        assert_eq!(Some(draft.graph.as_path()), app.root.as_deref());
    });

    // Retrying Quit while the draft is still held must stay open too.
    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::Quit));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(!app.quit_completed);
        assert_eq!(
            app.recovered_drafts
                .first()
                .map(|draft| draft.text.as_str()),
            Some("Book Friday train")
        );
    });

    // Copying is repeatable and no longer collects the draft, so Quit stays open.
    let copy = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"copy-draft".into())
            .unwrap()
            .bounds()
            .center()
    });
    window.simulate_click(copy, gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("Book Friday train")
        );
        assert_eq!(app.read(cx).recovered_drafts.len(), 1);
    });
    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::Quit));
    window.run_until_parked();
    window.update(|_, cx| assert!(!app.read(cx).quit_completed));

    // Dismissing the draft is what lets Quit exit normally.
    let dismiss = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"dismiss-draft".into())
            .unwrap()
            .bounds()
            .center()
    });
    window.simulate_click(dismiss, gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(app.error.is_none());
    });
    window.update(|_, cx| cx.dispatch_action(&crate::app_menu::Quit));
    window.run_until_parked();
    window.update(|_, cx| assert!(app.read(cx).quit_completed));
}

#[gpui::test]
fn quitting_saves_a_newer_draft_after_an_in_flight_idless_rename(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
        app.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
        assert!(app.read(cx).in_flight);
        input.update(cx, |input, cx| {
            input.set_value("Book Saturday train", window, cx);
        });
        cx.dispatch_action(&crate::app_menu::Quit);
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("Book Saturday train")
    );
}

#[gpui::test]
fn quitting_keeps_the_field_draft_when_a_different_title_was_already_queued(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
        app.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
        assert!(app.read(cx).in_flight);
        input.update(cx, |input, cx| {
            input.set_value("Book Saturday train", window, cx);
        });
        app.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
        input.update(cx, |input, cx| {
            input.set_value("Book Friday train", window, cx);
        });
        cx.dispatch_action(&crate::app_menu::Quit);
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("Book Friday train")
    );
}

#[gpui::test]
fn quitting_does_not_overwrite_a_newer_external_title_seen_by_a_queued_refresh(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
        app.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
    });
    window.run_until_parked();
    // Simulate Logseq saving a newer title on disk while a refresh is in flight and Quit arrives.
    std::fs::write(
        page_path(&graph),
        "- DOING Book Sunday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();
    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.refresh(watch::FileChanges::everything(), cx);
        });
        assert!(app.read(cx).in_flight);
        cx.dispatch_action(&crate::app_menu::Quit);
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("Book Sunday train")
    );
}

#[gpui::test]
fn quitting_saves_a_reverted_draft_after_a_priority_only_refresh_and_queued_save(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;

    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    // Simulate a priority-only change on disk while the editor is open on "Book train".
    std::fs::write(
        page_path(&graph),
        "- DOING [#A] Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();
    window.update(|window, cx| {
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        // Start the priority-only refresh first.
        app.update(cx, |app, cx| {
            app.refresh(watch::FileChanges::everything(), cx);
        });
        assert!(app.read(cx).in_flight);
        // Queue a title save behind the refresh, then revert the field back to "Book train" and Quit.
        input.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.set_value("Book Friday train", window, cx);
        });
        app.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
        input.update(cx, |input, cx| {
            input.set_value("Book train", window, cx);
        });
        cx.dispatch_action(&crate::app_menu::Quit);
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    let text = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(text.contains("[#A] Book train"), "{text}");
    assert!(!text.contains("Book Friday train"), "{text}");
}

#[gpui::test]
fn quitting_preserves_a_refreshed_external_title_across_a_queued_priority_edit(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    // Simulate Logseq changing the title on disk while the editor field stays untouched.
    std::fs::write(
        page_path(&graph),
        "- DOING Book Sunday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();
    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            let task = app.editor.as_ref().unwrap().task.clone();
            app.refresh(watch::FileChanges::everything(), cx);
            assert!(app.in_flight);
            app.enqueue(
                Command::Edit {
                    id: task,
                    change: Change::Priority(Some(logseq_graph::domain::Priority::A)),
                },
                cx,
            );
        });
        cx.dispatch_action(&crate::app_menu::Quit);
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(!app.quit_after_save);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    let text = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(text.contains("[#A] Book Sunday train"), "{text}");
}
