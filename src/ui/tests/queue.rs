//! The work queue: edits and refreshes issued while other work is in flight.

use super::*;

fn call_mcp(
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
    name: &str,
    arguments: serde_json::Value,
) -> serde_json::Value {
    let (reply, response) = async_channel::bounded(1);
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.enqueue(
                Command::Mcp {
                    request: mcp::Request {
                        id: serde_json::json!(1),
                        kind: mcp::RequestKind::Call {
                            name: name.to_owned(),
                            arguments,
                        },
                    },
                    reply,
                },
                cx,
            );
        });
    });
    window.run_until_parked();
    let response: serde_json::Value = serde_json::from_str(&response.try_recv().unwrap()).unwrap();
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

#[gpui::test]
fn mcp_writes_dismiss_only_same_page_status_undo(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;
    use serde_json::json;

    let (graph, view, window) = open_graph(cx, "- DOING alpha\n");
    std::fs::write(graph_root(&graph).join("pages/Other.md"), "- DOING beta\n").unwrap();
    window.update(|_, cx| view.update(cx, |app, cx| app.update_graph(None, cx)));
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let index = app
                .tasks
                .iter()
                .position(|task| task.title == "alpha")
                .unwrap();
            app.update_graph(Some((index, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    let (alpha, beta) = window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.undo.is_some());
        let id = |title| {
            app.tasks
                .iter()
                .find(|task| task.title == title)
                .unwrap()
                .reference_id()
        };
        (id("alpha"), id("beta"))
    });
    for (name, arguments, is_error, keep_undo) in [
        ("list_current_tasks", json!({}), false, true),
        (
            "append_progress",
            json!({"task_id": alpha, "text": ""}),
            true,
            true,
        ),
        (
            "append_progress",
            json!({"task_id": beta, "text": "Other page"}),
            false,
            true,
        ),
        (
            "append_progress",
            json!({"task_id": alpha, "text": "Same page"}),
            false,
            false,
        ),
    ] {
        let response = call_mcp(&view, window, name, arguments);
        assert_eq!(response["isError"], json!(is_error), "{response}");
        window.update(|_, cx| {
            assert_eq!(
                view.read(cx).undo.is_some(),
                keep_undo,
                "{name}: {response}"
            );
        });
    }
}

#[gpui::test]
fn mcp_append_keeps_the_task_identity_and_the_unsaved_draft(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;
    use serde_json::json;

    let (_graph, view, window) = open_graph(cx, "- DOING Parent\n  - Note\n    - Leaf\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();
    let (old, reference, completed_at) = window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let task = &app.tasks[0];
            let old = task.id().clone();
            let reference = task.reference_id();
            let completed_at = app.activity.time(task).unwrap();
            app.selected = Some(old.clone());
            app.list_expansion.insert(old.clone(), true);
            app.show_editor(0, window, cx);
            app.editor.as_ref().unwrap().input.update(cx, |input, cx| {
                input.set_value("Unsaved draft", window, cx);
            });
            (old, reference, completed_at)
        })
    });
    let response = call_mcp(
        &view,
        window,
        "append_progress",
        json!({"task_id": reference, "text": "Agent progress"}),
    );
    assert_eq!(response["isError"], json!(false), "{response}");
    window.update(|_, cx| {
        let app = view.read(cx);
        let task = &app.tasks[0];
        // Appending a note grants no `id::`, so the task keeps the identity it was read with.
        assert_eq!(task.id(), &old);
        assert_eq!(app.selected.as_ref(), Some(task.id()));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(&editor.task, task.id());
        assert_eq!(editor.input.read(cx).value().as_str(), "Unsaved draft");
        assert_eq!(app.list_expansion.get(task.id()), Some(&true));
        assert_eq!(app.activity.time(task), Some(completed_at));
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn mcp_append_rebinds_shifted_drafts_and_queued_edits_without_aliasing(
    cx: &mut gpui::TestAppContext,
) {
    use logseq_graph::domain::TaskMarker;
    use serde_json::json;

    let (_graph, view, window) = open_graph(cx, "- DOING Same\n- DOING Same\n- DOING Same\n");
    let (reply, response) = async_channel::bounded(1);
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let parent = app.tasks[0].reference_id();
            let second = app.tasks[1].id().clone();
            let third = app.tasks[2].id().clone();
            app.selected = Some(third.clone());
            app.list_expansion.insert(second.clone(), false);
            app.list_expansion.insert(third, true);
            app.show_editor(2, window, cx);
            app.editor.as_ref().unwrap().input.update(cx, |input, cx| {
                input.set_value("Unsaved third task", window, cx);
            });
            app.enqueue(
                Command::Mcp {
                    request: mcp::Request {
                        id: json!(1),
                        kind: mcp::RequestKind::Call {
                            name: "append_progress".into(),
                            arguments: json!({"task_id": parent, "text": "Parent progress"}),
                        },
                    },
                    reply,
                },
                cx,
            );
            app.queue_edit(second, Change::Status(TaskMarker::Todo), cx);
        });
    });
    window.run_until_parked();
    let response: serde_json::Value = serde_json::from_str(&response.try_recv().unwrap()).unwrap();
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    window.update(|_, cx| {
        let app = view.read(cx);
        let mut tasks: Vec<_> = app.tasks.iter().collect();
        tasks.sort_by_key(|task| task.block_position());
        assert_eq!(tasks[1].status, TaskMarker::Todo);
        assert_eq!(tasks[2].status, TaskMarker::Doing);
        assert_eq!(app.selected.as_ref(), Some(tasks[2].id()));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(&editor.task, tasks[2].id());
        assert_eq!(editor.input.read(cx).value().as_str(), "Unsaved third task");
        assert_eq!(app.list_expansion.get(tasks[1].id()), Some(&false));
        assert_eq!(app.list_expansion.get(tasks[2].id()), Some(&true));
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn mcp_delete_bullet_preserves_completion_history_for_shifted_identical_tasks(
    cx: &mut gpui::TestAppContext,
) {
    use logseq_graph::domain::TaskMarker;
    use serde_json::json;

    let (graph, view, window) = open_graph(
        cx,
        "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n  - Note to remove\n    id:: 22222222-2222-4222-8222-222222222222\n- DOING Same\n- DOING Same\n",
    );
    let activity_log = graph.path().join("activity.tsv");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.activity = Activity::at(activity_log.clone()).unwrap();
            let first = app
                .tasks
                .iter()
                .position(|task| task.title == "Same")
                .unwrap();
            app.update_graph(Some((first, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(2));
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let second = app
                .tasks
                .iter()
                .rposition(|task| task.title == "Same")
                .unwrap();
            app.update_graph(Some((second, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();

    let (first_time, second_time) = window.update(|_, cx| {
        let app = view.read(cx);
        let mut same: Vec<_> = app
            .tasks
            .iter()
            .filter(|task| task.title == "Same")
            .collect();
        same.sort_by_key(|task| task.block_position());
        let first = app.activity.time(same[0]).unwrap();
        let second = app.activity.time(same[1]).unwrap();
        assert_ne!(first, second);
        (first, second)
    });

    let context = call_mcp(
        &view,
        window,
        "get_task_context",
        json!({"task_id": "id:11111111-1111-4111-8111-111111111111"}),
    );
    let version = context["structuredContent"]["outline"][0]["version"]
        .as_str()
        .unwrap()
        .to_owned();
    let deleted = call_mcp(
        &view,
        window,
        "delete_bullet",
        json!({
            "block_id": "id:22222222-2222-4222-8222-222222222222",
            "version": version,
        }),
    );
    assert_eq!(deleted["isError"], json!(false), "{deleted}");

    let reloaded = Activity::at(activity_log).unwrap();
    window.update(|_, cx| {
        let app = view.read(cx);
        let mut same: Vec<_> = app
            .tasks
            .iter()
            .filter(|task| task.title == "Same")
            .collect();
        same.sort_by_key(|task| task.block_position());
        assert_eq!(same.len(), 2);
        assert_eq!(app.activity.time(same[0]), Some(first_time));
        assert_eq!(app.activity.time(same[1]), Some(second_time));
        assert_eq!(reloaded.time(same[0]), Some(first_time));
        assert_eq!(reloaded.time(same[1]), Some(second_time));
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn folding_dismisses_status_undo_when_its_page_version_changes(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, "- DOING Parent\n  - Note\n    - Leaf\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert!(app.undo.is_some());
            let parent = &app.tasks[0];
            let fold = parent.outline()[0].fold().clone();
            app.queue_edit(parent.id().clone(), Change::FoldBlock(fold, true), cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.undo.is_none());
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- TODO Parent\n  - Note\n    collapsed:: true\n    - Leaf\n"
    );
}

#[gpui::test]
fn non_writing_edits_keep_status_undo(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, "- DOING alpha\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    for change in [
        Change::Status(TaskMarker::Todo),
        Change::Title("alpha".into()),
        Change::Title(String::new()),
    ] {
        let shown = window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let shown = app.undo.as_ref().unwrap().shown;
                app.update_graph(Some((0, change)), cx);
                shown
            })
        });
        window.run_until_parked();
        window.update(|_, cx| {
            assert_eq!(view.read(cx).undo.as_ref().unwrap().shown, shown);
        });
    }
    window.update(|_, cx| view.update(cx, |app, cx| app.undo_status(cx)));
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING alpha\n"
    );
    window.update(|_, cx| assert!(view.read(cx).error.is_none()));
}

#[gpui::test]
fn folding_another_page_keeps_status_undo(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, "- DOING alpha\n");
    let other = graph_root(&graph).join("pages/Other.md");
    std::fs::write(&other, "- DOING beta\n  - Note\n").unwrap();
    window.update(|_, cx| view.update(cx, |app, cx| app.update_graph(None, cx)));
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let index = app
                .tasks
                .iter()
                .position(|task| task.title == "alpha")
                .unwrap();
            app.update_graph(Some((index, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let other = app.tasks.iter().find(|task| task.title == "beta").unwrap();
            app.queue_edit(
                other.id().clone(),
                Change::FoldBlock(other.fold().clone(), true),
                cx,
            );
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert!(app.undo.is_some());
            assert!(app.error.is_none(), "{:?}", app.error);
            app.undo_status(cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING alpha\n"
    );
    assert_eq!(
        std::fs::read_to_string(other).unwrap(),
        "- DOING beta\n  collapsed:: true\n  - Note\n"
    );
}

#[gpui::test]
fn jump_shortcut_opens_the_selected_blocks_logseq_url(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("o");
    window.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("logseq://graph/graph?block-id=62222222-2222-2222-2222-222222222222")
    );
}

#[gpui::test]
fn jump_keeps_the_editor_and_queued_edit_on_the_new_id(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let executor = cx.executor();
    let (_graph, view, window) = open_graph(cx, "- DOING alpha\n");
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    let original = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let id = app.editor.as_ref().unwrap().task.clone();
            app.jump_to_source(id.clone(), cx);
            app.queue_edit(id.clone(), Change::Status(TaskMarker::Todo), cx);
            id
        })
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let task = &app.tasks[0];
        assert_ne!(task.id(), &original);
        assert_eq!(
            app.editor.as_ref().map(|editor| &editor.task),
            Some(task.id())
        );
        assert_eq!(app.selected.as_ref(), Some(task.id()));
        assert_eq!(task.status, TaskMarker::Todo);
    });
    let id = ids_by_title(window, &view)["alpha"].clone();
    let block_id = id.as_ref().strip_prefix("id:").unwrap();
    assert_eq!(cx.opened_url(), None);
    executor.advance_clock(std::time::Duration::from_millis(2500));
    executor.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some(format!("logseq://graph/graph?block-id={block_id}").as_str())
    );
}

#[gpui::test]
fn jumping_from_a_deadline_task_saves_the_draft_and_leaves_it_editable(
    cx: &mut gpui::TestAppContext,
) {
    use logseq_graph::domain::TaskMarker;

    let deadline = "  DEADLINE: <2026-12-01 Tue>\n";
    let (graph, view, window) = open_graph(cx, &format!("- DOING alpha\n{deadline}"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    let original = window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            let id = editor.task.clone();
            assert_eq!(app.selected.as_ref(), Some(&id));
            editor.input.update(cx, |input, cx| {
                input.set_value("draft title", window, cx);
            });
            app.jump_to_source(id.clone(), cx);
            id
        })
    });
    window.run_until_parked();
    let path = page_path(&graph);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!("- DOING draft title\n{deadline}")
    );
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let id = app.tasks[0].id();
            assert_ne!(id, &original);
            assert_eq!(&app.editor.as_ref().unwrap().task, id);
            assert_eq!(app.selected.as_ref(), Some(id));
            app.update_graph(Some((0, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!("- TODO draft title\n{deadline}")
    );
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("logseq://graph/graph?page=Tasks")
    );
}

#[gpui::test]
fn status_undo_survives_a_jump_that_assigns_an_id(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, "- DOING alpha\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Todo))), cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert!(app.undo.is_some());
            app.jump_to_source(app.tasks[0].id().clone(), cx);
        });
    });
    window.run_until_parked();
    let durable = ids_by_title(window, &view)["alpha"].clone();
    let block_id = durable.as_ref().strip_prefix("id:").unwrap();
    window.update(|_, cx| view.update(cx, |app, cx| app.undo_status(cx)));
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        format!("- DOING alpha\n  id:: {block_id}\n")
    );
    assert_eq!(ids_by_title(window, &view)["alpha"], durable);
}

#[gpui::test]
fn back_to_back_edits_both_take_effect(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let alpha = app.task_index(&ids["alpha"]).unwrap();
            let beta = app.task_index(&ids["beta"]).unwrap();
            app.update_graph(Some((alpha, Change::Complete)), cx);
            // The first edit owns the store now; the second used to be dropped on the floor.
            app.update_graph(Some((beta, Change::Complete)), cx);
            assert!(app.busy());
            assert!(app.in_flight);
            assert_eq!(app.pending.len(), 1);
        });
    });
    window.run_until_parked();
    let statuses = window.update(|_, cx| {
        let app = view.read(cx);
        assert!(!app.in_flight);
        assert!(app.pending.is_empty());
        app.tasks
            .iter()
            .map(|task| (task.title.clone(), task.status))
            .collect::<HashMap<_, _>>()
    });
    assert_eq!(statuses["alpha"], TaskMarker::Done);
    assert_eq!(statuses["beta"], TaskMarker::Done);
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.contains("DONE alpha"),
        "page did not keep the first edit: {page}"
    );
    assert!(
        page.contains("DONE beta"),
        "page did not keep the second edit: {page}"
    );
}

#[gpui::test]
fn an_edit_issued_during_a_refresh_still_lands(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let alpha = app.task_index(&ids["alpha"]).unwrap();
            // A full reload from disk is in flight; the user's completion must still be queued.
            app.update_graph(None, cx);
            app.update_graph(Some((alpha, Change::Complete)), cx);
            assert!(app.busy());
            assert!(app.in_flight);
            assert_eq!(app.pending.len(), 1);
        });
    });
    window.run_until_parked();
    let (status, error) = window.update(|_, cx| {
        let app = view.read(cx);
        let status = app
            .tasks
            .iter()
            .find(|task| task.title == "alpha")
            .map(|task| task.status);
        assert!(!app.in_flight);
        assert!(app.pending.is_empty());
        (status, app.error.clone())
    });
    assert_eq!(status, Some(TaskMarker::Done));
    assert_eq!(error, None);
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.contains("DONE alpha"),
        "page did not keep the edit made during the refresh: {page}"
    );
}

#[gpui::test]
fn selection_survives_a_refresh_that_reorders_tasks(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
    refresh(&graph, &reordered_page(), &view, window);
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
    // j/k continue from the selected task's new row: gamma, alpha, beta.
    window.simulate_keystrokes("k");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["alpha"].clone())
    );
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
}
