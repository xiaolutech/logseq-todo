//! Concurrent write and watcher refresh stress tests through `TodoApp`'s work queue.

use logseq_graph::domain::{Priority, TaskMarker};
use serde_json::json;

use super::*;

#[gpui::test]
fn interleaved_edits_mcp_writes_and_watcher_refreshes_settle_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let path = page_path(&graph);
    let relative = std::path::PathBuf::from("pages/Tasks.md");

    for round in 0..12 {
        // Simulate Logseq appending a note to the page before the app's queued burst runs.
        let note = format!("Logseq round {round}");
        let mut on_disk = std::fs::read_to_string(&path).unwrap();
        on_disk.push_str(&format!("- {note}\n"));
        std::fs::write(&path, &on_disk).unwrap();

        let (reply, response) = async_channel::bounded(1);
        window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let ids: HashMap<_, _> = app
                    .tasks
                    .iter()
                    .map(|task| (task.title.clone(), task.id().clone()))
                    .collect();
                app.refresh(
                    watch::FileChanges {
                        full: false,
                        paths: [relative.clone()].into_iter().collect(),
                        ..Default::default()
                    },
                    cx,
                );
                if let Some(alpha) = ids.get("alpha").cloned() {
                    let priority = if round % 2 == 0 {
                        Some(Priority::A)
                    } else {
                        Some(Priority::B)
                    };
                    app.queue_edit(alpha, Change::Priority(priority), cx);
                }
                if let Some(beta) = ids.get("beta").cloned() {
                    let marker = if round % 2 == 0 {
                        TaskMarker::Todo
                    } else {
                        TaskMarker::Doing
                    };
                    app.queue_edit(beta, Change::Status(marker), cx);
                }
                app.enqueue(
                    Command::Mcp {
                        request: mcp::Request {
                            id: json!(round),
                            kind: mcp::RequestKind::Call {
                                name: "create_task".into(),
                                arguments: json!({
                                    "title": format!("MCP task {round}"),
                                    "page": "Tasks",
                                }),
                            },
                        },
                        reply,
                    },
                    cx,
                );
                app.refresh(
                    watch::FileChanges {
                        full: false,
                        paths: [relative.clone()].into_iter().collect(),
                        ..Default::default()
                    },
                    cx,
                );
            });
        });
        window.run_until_parked();

        let answer: serde_json::Value =
            serde_json::from_str(&response.try_recv().unwrap()).unwrap();
        assert!(answer.get("error").is_none(), "round {round}: {answer}");

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(
            content.contains(&note),
            "round {round}: Logseq note was lost:\n{content}"
        );
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(!app.busy(), "round {round}: queue should drain completely");
            assert!(app.store.is_some(), "round {round}: store must be restored");
        });
    }

    // Final refresh should bring the UI task list into exact agreement with a fresh store.
    window.update(|_, cx| view.update(cx, |app, cx| app.update_graph(None, cx)));
    window.run_until_parked();

    let verify_tmp = tempfile::tempdir().unwrap();
    let mut fresh = TaskStore::open_at(
        &graph_root(&graph),
        &verify_tmp.path().join("verify.sqlite"),
    )
    .unwrap();
    let expected = fresh.list(fixture_clock().date_naive(), true).unwrap();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks.len(), expected.len());
        assert!(app.skipped_pages.is_empty());
    });
}

#[gpui::test]
fn external_rewrite_during_queued_title_edit_holds_draft_without_clobbering(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let path = page_path(&graph);

    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.run_until_parked();

    let task_id = window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("Unsaved local draft", window, cx);
            });
            editor.task.clone()
        })
    });

    // Simulate Logseq modifying the same task on disk before the queued title edit executes.
    let logseq_page = durable_page("alpha edited in Logseq");
    std::fs::write(&path, &logseq_page).unwrap();

    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.queue_edit(
                task_id.clone(),
                Change::Title("Unsaved local draft".into()),
                cx,
            );
            app.jump_to_source(task_id, cx);
            app.refresh(watch::FileChanges::everything(), cx);
        });
    });
    window.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        logseq_page,
        "stale title edit must never overwrite Logseq's edit on disk"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(!app.busy());
        assert!(app.store.is_some());
        let draft = app
            .recovered_drafts
            .first()
            .expect("the conflict keeps a draft");
        assert_eq!(draft.text, "Unsaved local draft");
        assert_eq!(
            Some(&draft.task),
            app.tasks
                .iter()
                .find(|task| task.title == "alpha edited in Logseq")
                .map(Task::id)
        );
        assert_eq!(Some(draft.graph.as_path()), app.root.as_deref());
        assert!(
            app.error.is_none(),
            "conflict should surface as draft, not error: {:?}",
            app.error
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "alpha edited in Logseq")
        );
    });
}
