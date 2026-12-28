//! End-to-end regression coverage for tasks that state no `id::` property.
//!
//! The product decision is that tasks and blocks never receive an automatic `id::` UUID or any
//! other property of the app's own (ADR-0006, ADR-0016, logseq-graph ADR-0005/0019). These tests
//! drive the real `TaskStore` and MCP tools over Markdown files, read the bytes back as a consumer
//! would, and reopen the graph with a fresh SQLite index to prove the no-UID path stays reliable.
//!
//! The two identity layers are checked together:
//! - `Task::id()` is a deterministic hash of page, position and text, so it survives an index
//!   rebuild and changes when a block's own text or position changes.
//! - `Task::reference_id()` is the projection-scoped `ephemeral:<uuid>` reference the MCP surface
//!   hands out: valid across reloads of the projection, expiring on a rewrite, deletion, ambiguous
//!   alignment or index rebuild, and never aliasing a neighbouring block.

use std::{collections::HashMap, fs, path::Path};

use chrono::NaiveDate;
use logseq_todo::mcp::execute_result;
use logseq_todo::tasks::{Horizon, Task, TaskStore};
use serde_json::{Value, json};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
}

struct Graph {
    tmp: tempfile::TempDir,
    root: std::path::PathBuf,
}

impl Graph {
    fn with_pages(pages: &[(&str, &str)]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        for (path, source) in pages {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, source).unwrap();
        }
        Self { tmp, root }
    }

    fn open(&self, index_name: &str) -> TaskStore {
        let index = self.tmp.path().join(index_name);
        TaskStore::open_at(&self.root, &index).unwrap()
    }

    fn files(&self) -> Vec<std::path::PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "md") {
                    out.push(path);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out.sort();
        out
    }

    fn assert_no_app_properties(&self) {
        for path in self.files() {
            let text = fs::read_to_string(&path).unwrap();
            for property in ["id::", "source::", "op::"] {
                assert!(
                    !text.contains(property),
                    "{property} appeared in {}:\n{text}",
                    path.display()
                );
            }
        }
    }
}

fn call(store: &mut TaskStore, tasks: &[Task], name: &str, args: Value) -> Value {
    execute_result(store, tasks, day(), Horizon::default(), name, &args)
}

fn error_code(result: &Value) -> &str {
    result["structuredContent"]["error"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("expected an error result: {result}"))
}

#[test]
fn the_no_uid_task_path_survives_a_full_workflow_and_index_rebuild() {
    let graph = Graph::with_pages(&[
        (
            "pages/Studio.md",
            concat!(
                "- TODO Write release notes\n",
                "  SCHEDULED: <2026-12-03 Thu>\n",
                "  - Outline bullets\n",
                "- TODO Untouched across reopen\n",
                "- TODO Review pull request\n",
            ),
        ),
        ("journals/2026_12_03.md", "- TODO Journal task\n"),
    ]);
    let mut store = graph.open("first-index.sqlite");
    let tasks = store.list(day(), true).unwrap();
    assert_eq!(tasks.len(), 4);
    for task in &tasks {
        assert!(task.id().as_ref().starts_with("block:"), "{}", task.id());
        assert!(task.reference_id().starts_with("ephemeral:"));
    }
    graph.assert_no_app_properties();

    let listed = call(&mut store, &tasks, "list_current_tasks", json!({}));
    assert_eq!(listed["isError"], false, "{listed}");
    let rows = listed["structuredContent"].as_array().unwrap();
    let row = |title: &str| {
        rows.iter()
            .find(|row| row["title"] == title)
            .unwrap_or_else(|| panic!("{title} missing from {listed}"))
    };
    let notes_id = row("Write release notes")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let journal_id = row("Journal task")["id"].as_str().unwrap().to_owned();
    for id in [&notes_id, &journal_id] {
        assert!(id.starts_with("ephemeral:"), "{id}");
    }

    // Append progress to the task on a page and to the one on a journal day.
    for id in [&notes_id, &journal_id] {
        let appended = call(
            &mut store,
            &tasks,
            "append_progress",
            json!({ "task_id": id, "text": "First progress note" }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        assert_eq!(appended["structuredContent"]["parent_id"], id.as_str());
        assert!(
            appended["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );
    }
    graph.assert_no_app_properties();

    // Start, append through both the old and the remapped reference, then complete.
    let started = call(
        &mut store,
        &tasks,
        "start_task",
        json!({ "task_id": notes_id, "expected_status": "TODO" }),
    );
    assert_eq!(started["isError"], false, "{started}");
    let current = started["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(current.starts_with("ephemeral:"), "{current}");
    assert_ne!(current, notes_id);
    for (label, id) in [("old", notes_id.as_str()), ("new", current.as_str())] {
        let appended = call(
            &mut store,
            &tasks,
            "append_progress",
            json!({ "task_id": id, "text": format!("Note via {label} reference") }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        assert_eq!(appended["structuredContent"]["parent_id"], current.as_str());
    }
    let completed = call(
        &mut store,
        &tasks,
        "complete_task",
        json!({ "task_id": current, "expected_status": "DOING" }),
    );
    assert_eq!(completed["isError"], false, "{completed}");
    assert_eq!(completed["structuredContent"]["status"], "DONE");
    assert!(
        completed["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .starts_with("ephemeral:")
    );

    // Create a task on a page, on a journal day and under the idless task itself. A caller
    // lists again after a write before naming the new reference as a parent.
    let fresh = store.list(day(), true).unwrap();
    for args in [
        json!({ "title": "Created on page", "page": "Studio" }),
        json!({ "title": "Created on journal", "page": "2026-12-03" }),
        json!({ "title": "Created under task", "parent_task_id": current }),
    ] {
        let created = call(&mut store, &fresh, "create_task", args.clone());
        assert_eq!(created["isError"], false, "{created} {args}");
        assert!(
            created["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:"),
            "{created}"
        );
    }
    graph.assert_no_app_properties();

    let studio = fs::read_to_string(graph.root.join("pages/Studio.md")).unwrap();
    assert!(studio.contains("- DONE Write release notes"), "{studio}");
    assert!(studio.contains("- TODO Created on page"), "{studio}");
    assert!(studio.contains("- TODO Created under task"), "{studio}");

    // A fresh SQLite index mints new ephemeral references; every old reference expires and a
    // write through one is refused without touching the file. The hash identity of a block whose
    // bytes and position did not change is still the same value, because it derives from
    // Markdown alone.
    let before_reopen = store.list(day(), true).unwrap();
    let references_before: Vec<String> = before_reopen.iter().map(Task::reference_id).collect();
    let untouched_id = before_reopen
        .iter()
        .find(|task| task.title == "Untouched across reopen")
        .unwrap()
        .id()
        .clone();
    drop(store);
    let mut rebuilt = graph.open("second-index.sqlite");
    let tasks_after = rebuilt.list(day(), true).unwrap();
    for old in &references_before {
        assert!(
            tasks_after.iter().all(|task| task.reference_id() != *old),
            "an ephemeral reference survived an index rebuild: {old}"
        );
    }
    let untouched = tasks_after
        .iter()
        .find(|task| task.title == "Untouched across reopen")
        .unwrap();
    assert_eq!(untouched.id(), &untouched_id);
    assert!(untouched.reference_id().starts_with("ephemeral:"));

    let before_stale = fs::read(graph.root.join("pages/Studio.md")).unwrap();
    for old in &references_before {
        let refused = call(
            &mut rebuilt,
            &tasks_after,
            "append_progress",
            json!({ "task_id": old, "text": "after rebuild" }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(error_code(&refused), "stale");
    }
    assert_eq!(
        fs::read(graph.root.join("pages/Studio.md")).unwrap(),
        before_stale
    );
    graph.assert_no_app_properties();
}

#[test]
fn external_edits_on_an_idless_graph_expire_references_instead_of_aliasing() {
    let graph = Graph::with_pages(&[(
        "pages/Studio.md",
        "- TODO First\n- TODO Second\n- TODO Same\n- TODO Same\n- TODO Same\n",
    )]);
    let mut store = graph.open("first-index.sqlite");
    let tasks = store.list(day(), true).unwrap();
    let first = &tasks[0];
    let first_ref = first.reference_id();
    let twin_refs: Vec<_> = tasks[2..].iter().map(Task::reference_id).collect();
    let named: HashMap<String, String> = tasks
        .iter()
        .map(|task| (task.reference_id(), task.block_text().to_owned()))
        .collect();

    // An external editor rewrites one block and deletes one of the identical twins at once.
    let edited = concat!(
        "- TODO First, rewritten in Logseq\n",
        "- TODO Second\n",
        "- TODO Same\n",
        "- TODO Same\n",
    );
    fs::write(graph.root.join("pages/Studio.md"), edited).unwrap();
    let after = store
        .reload_paths(day(), &[std::path::PathBuf::from("pages/Studio.md")])
        .unwrap()
        .unwrap();
    assert_eq!(after.len(), 4);
    // Content exactness: every old reference that still resolves names the block it was read
    // with, never a neighbour, and the rewritten block's reference is gone.
    assert!(after.iter().all(|task| task.reference_id() != first_ref));
    assert!(
        after.iter().all(|task| task.reference_id() != twin_refs[0]
            && task.reference_id() != twin_refs[1]
            && task.reference_id() != twin_refs[2]),
        "a survivor inherited a deleted twin's reference"
    );
    for task in &after {
        if let Some(text) = named.get(&task.reference_id()) {
            assert_eq!(task.block_text(), text, "a reference aliased another block");
        }
    }

    // Every stale reference is refused with `stale`, including the expired twin references, and
    // not one byte of the Markdown is touched.
    let before = fs::read(graph.root.join("pages/Studio.md")).unwrap();
    for reference in std::iter::once(&first_ref).chain(twin_refs.iter()) {
        let refused = call(
            &mut store,
            &after,
            "append_progress",
            json!({ "task_id": reference, "text": "stale note" }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(error_code(&refused), "stale");
    }
    assert_eq!(
        fs::read(graph.root.join("pages/Studio.md")).unwrap(),
        before
    );

    // Inserting a block above shifts every position; any reference that survives must still name
    // the same block's text, and the new block never inherits an old reference.
    let inserted = format!("- TODO Inserted above\n{edited}");
    fs::write(graph.root.join("pages/Studio.md"), &inserted).unwrap();
    let shifted = store.list(day(), true).unwrap();
    assert_eq!(shifted.len(), 5);
    for task in &shifted {
        if let Some(text) = named.get(&task.reference_id()) {
            assert_eq!(
                task.block_text(),
                text,
                "an insertion aliased another block"
            );
        }
    }
    let inserted_id = shifted
        .iter()
        .find(|task| task.title == "Inserted above")
        .unwrap()
        .reference_id();
    assert!(
        !named.contains_key(&inserted_id),
        "the inserted block inherited an old reference"
    );
    graph.assert_no_app_properties();
}
