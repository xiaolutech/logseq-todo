//! The editor: staying bound to its task and keeping an unsaved draft across a refresh.

use super::*;

#[gpui::test]
fn open_task_menu_items_follow_their_task_after_reorder(cx: &mut gpui::TestAppContext) {
    use super::super::appearance::{actions::TaskAction, task_controls::task_menu_item};
    use gpui_component::menu::PopupMenuItem;
    use logseq_graph::domain::{Priority, TaskMarker};

    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    let items = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let actions = app.view_actions(cx);
            [
                task_menu_item(
                    "CANCELED".into(),
                    false,
                    ids["alpha"].clone(),
                    TaskAction::Status(TaskMarker::Canceled),
                    &actions,
                ),
                task_menu_item(
                    "A".into(),
                    false,
                    ids["alpha"].clone(),
                    TaskAction::Priority(Some(Priority::A)),
                    &actions,
                ),
            ]
        })
    });
    refresh(&graph, &reordered_page(), &view, window);
    for item in items {
        let PopupMenuItem::Item {
            handler: Some(handler),
            ..
        } = item
        else {
            panic!("expected a clickable menu item");
        };
        window.update(|window, cx| handler(&gpui::ClickEvent::default(), window, cx));
        window.run_until_parked();
    }
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("CANCELED [#A] alpha"), "{page}");
    assert!(page.contains("DOING gamma"), "{page}");
}

#[gpui::test]
fn task_menu_actions_are_scoped_to_the_graph_that_created_them(cx: &mut gpui::TestAppContext) {
    use super::super::appearance::{actions::TaskAction, task_controls::task_menu_item};
    use gpui_component::menu::PopupMenuItem;
    use logseq_graph::domain::TaskMarker;

    let source = durable_page("alpha");
    let (previous, view, window) = open_graph(cx, &source);
    let id = ids_by_title(window, &view)["alpha"].clone();
    let item = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            task_menu_item(
                "CANCELED".into(),
                false,
                id.clone(),
                TaskAction::Status(TaskMarker::Canceled),
                &app.view_actions(cx),
            )
        })
    });
    let next_source = durable_page("another graph's task");
    let (next, mut store) = graph(&next_source);
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            // Seed the next session without starting native watchers on the test scheduler.
            app.graph_generation += 1;
            app.store = Some(store);
            app.tasks = tasks;
            app.root = Some(next.path().join("graph"));
            cx.notify();
        });
    });
    window.run_until_parked();
    assert_eq!(ids_by_title(window, &view)["another graph's task"], id);
    let PopupMenuItem::Item {
        handler: Some(handler),
        ..
    } = item
    else {
        panic!("expected a clickable menu item");
    };
    window.update(|window, cx| handler(&gpui::ClickEvent::default(), window, cx));
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&next)).unwrap(),
        next_source
    );
    assert_eq!(
        std::fs::read_to_string(page_path(&previous)).unwrap(),
        source
    );
}

#[gpui::test]
fn the_editor_stays_bound_to_its_task_across_a_refresh(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    assert_eq!(
        window.update(|_, cx| view
            .read(cx)
            .editor
            .as_ref()
            .map(|editor| editor.task.clone())),
        Some(ids["alpha"].clone())
    );
    refresh(&graph, &reordered_page(), &view, window);
    let editing = window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref()?;
        let index = app.task_index(&editor.task)?;
        Some((app.tasks[index].title.clone(), editor.task.clone()))
    });
    assert_eq!(editing, Some(("alpha".to_owned(), ids["alpha"].clone())));
}

#[gpui::test]
fn an_external_title_change_keeps_the_unsaved_draft(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor
                .input
                .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, window);
    assert_eq!(
        window.update(|_, cx| view.read(cx).external_draft.clone()),
        Some("unsaved draft".to_owned())
    );
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
}

#[gpui::test]
fn a_rejected_title_save_does_not_retry_against_the_external_title(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
        });
    });
    let external = durable_page("alpha rewritten");
    std::fs::write(page_path(&graph), &external).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert!(app.save_editor(cx));
            // A second save event can arrive while the first is still running.
            app.save_editor(cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            // The blur callback uses the same save path.
            app.save_editor(cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        external
    );
    assert_eq!(
        window.update(|_, cx| view.read(cx).external_draft.clone()),
        Some("unsaved draft".to_owned())
    );
}
