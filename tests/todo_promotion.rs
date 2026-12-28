//! A plain outline block promoted by a leading task marker.
//!
//! Issue #139: the Zoom outline writes a note's text through `BlockEdit::Text`,
//! `BlockEdit::InsertAfter` and `BlockEdit::Append`. When that text starts with a task marker the
//! block becomes a task, so these tests take the real store write path, inspect the exact bytes
//! written to the page, then reopen the graph from disk and assert the block is projected back as
//! a `Task` with the written status and title.
//!
//! The file-side rule is logseq-graph's `TaskMarker::leading`: the ten uppercase markers, at the
//! first byte of the block's text, followed by whitespace and something that is not whitespace.

use std::{fs, path::PathBuf};

use chrono::NaiveDate;
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::tasks::{BlockAt, BlockEdit, Change, Horizon, TaskId, TaskStore, View};

const PARENT_ID: &str = "61111111-1111-1111-1111-111111111111";
const NOTE_ID: &str = "6571b3d2-0000-4000-8000-000000000001";

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
}

/// A one-page graph: `Tasks.md` starts with a durable parent task holding one plain note.
struct Graph {
    tmp: tempfile::TempDir,
    root: PathBuf,
    page: PathBuf,
    index: PathBuf,
}

impl Graph {
    fn with_source(source: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
        let page = pages.join("Tasks.md");
        fs::write(&page, source).unwrap();
        let index = tmp.path().join("index.sqlite");
        Self {
            tmp,
            root,
            page,
            index,
        }
    }

    fn with_note() -> Self {
        Self::with_source(&format!("- DOING Parent\n  id:: {PARENT_ID}\n  - Note\n"))
    }

    fn open(&self) -> TaskStore {
        TaskStore::open_at(&self.root, &self.index).unwrap()
    }

    /// Opens the graph with a brand-new SQLite index, so nothing can come from a cached read:
    /// every fact is reprojected from the bytes on disk.
    fn reload_from_disk(&self) -> TaskStore {
        TaskStore::open_at(&self.root, &self.tmp.path().join("reloaded.sqlite")).unwrap()
    }

    fn bytes(&self) -> String {
        fs::read_to_string(&self.page).unwrap()
    }
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Text,
    After,
    Append,
}

const EDITS: [Shape; 3] = [Shape::Text, Shape::After, Shape::Append];

fn edit_of(shape: Shape, text: &str) -> BlockEdit {
    let note = BlockAt {
        index: 0,
        text: "Note".to_owned(),
    };
    match shape {
        Shape::Text => BlockEdit::Text(note, text.to_owned()),
        Shape::After => BlockEdit::InsertAfter(note, text.to_owned()),
        Shape::Append => BlockEdit::Append(text.to_owned()),
    }
}

/// The page a promoted `MARKER Buy milk` block under the `Parent` task must leave on disk.
fn expected_page(shape: Shape, marker: TaskMarker) -> String {
    let promoted = format!("{} Buy milk", marker.as_str());
    let note = match shape {
        Shape::Text => format!("  - {promoted}\n"),
        Shape::After | Shape::Append => format!("  - Note\n  - {promoted}\n"),
    };
    format!("- DOING Parent\n  id:: {PARENT_ID}\n{note}")
}

/// The list view a date-less `TODO`-page task of this marker belongs to.
fn view_of(marker: TaskMarker) -> View {
    match marker {
        TaskMarker::Doing | TaskMarker::Now | TaskMarker::InProgress => View::Today,
        TaskMarker::Done | TaskMarker::Canceled | TaskMarker::Cancelled => View::Completed,
        TaskMarker::Waiting | TaskMarker::Wait => View::Waiting,
        TaskMarker::Todo | TaskMarker::Later => View::Anytime,
    }
}

#[test]
fn every_task_marker_promotes_a_plain_note_through_each_outliner_edit() {
    for marker in TaskMarker::ALL {
        for shape in EDITS {
            let graph = Graph::with_note();
            let mut store = graph.open();
            let parent = store
                .list(day(), true)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Parent")
                .unwrap();
            store
                .edit(
                    &parent,
                    Change::Block(edit_of(shape, &format!("{} Buy milk", marker.as_str()))),
                )
                .unwrap();

            assert_eq!(
                graph.bytes(),
                expected_page(shape, marker),
                "{marker} via {shape:?}: the promotion writes the bare marker and title, no stray \
                 bullet or property"
            );
            drop(store);

            // Reopen from disk with a fresh index: the block must project as a Task again.
            let mut reloaded = graph.reload_from_disk();
            let tasks = reloaded.list(day(), true).unwrap();
            assert_eq!(
                tasks.len(),
                2,
                "{marker} via {shape:?}: the parent and the promoted task"
            );
            let promoted = tasks
                .iter()
                .find(|task| task.title == "Buy milk")
                .unwrap_or_else(|| panic!("{marker} via {shape:?}: no task titled `Buy milk`"));
            assert_eq!(promoted.status, marker, "{marker} via {shape:?}");
            assert_eq!(
                promoted.block_text(),
                format!("{} Buy milk", marker.as_str()),
                "{marker} via {shape:?}: the marker stays the first word"
            );
            assert_eq!(
                promoted.editable_text(),
                "Buy milk",
                "{marker} via {shape:?}: the title is everything after the marker"
            );

            // The Zoom reads the parent's outline entry and resolves its `task` through the task
            // list; after promotion that entry must point at the new task.
            let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
            let entry = parent
                .outline()
                .iter()
                .find(|entry| entry.source() == format!("{} Buy milk", marker.as_str()))
                .unwrap_or_else(|| panic!("{marker} via {shape:?}: no outline entry"));
            assert_eq!(
                entry.task(),
                Some(promoted.id()),
                "{marker} via {shape:?}: the outline entry is the promoted task"
            );
            match shape {
                Shape::Text => {
                    assert_eq!(parent.outline().len(), 1, "the note became the task");
                }
                Shape::After | Shape::Append => {
                    assert_eq!(parent.outline().len(), 2);
                    let note = &parent.outline()[0];
                    assert_eq!(note.source(), "Note");
                    assert_eq!(
                        note.task(),
                        None,
                        "the untouched note stays a note beside the new task"
                    );
                }
            }

            // The task list sees it in the view the marker's status belongs to.
            let view = view_of(marker);
            assert!(
                view.includes(promoted, day(), Horizon::default()),
                "{marker} via {shape:?}: listed in {view:?}"
            );
            // Today also holds the DOING parent; the other views hold only the promoted task.
            let expected_in_view = if view == View::Today { 2 } else { 1 };
            assert_eq!(
                tasks
                    .iter()
                    .filter(|task| view.includes(task, day(), Horizon::default()))
                    .count(),
                expected_in_view,
                "{marker} via {shape:?}: {view:?} holds the parent and the promoted task"
            );
        }
    }
}

#[test]
fn a_promoted_note_keeps_its_durable_id_and_its_property_lines() {
    let source = format!("- DOING Parent\n  id:: {PARENT_ID}\n  - Note\n    id:: {NOTE_ID}\n");
    let graph = Graph::with_source(&source);
    let mut store = graph.open();
    let parent = store
        .list(day(), true)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Parent")
        .unwrap();
    store
        .edit(
            &parent,
            Change::Block(BlockEdit::Text(
                BlockAt {
                    index: 0,
                    text: "Note".to_owned(),
                },
                "TODO Buy milk".to_owned(),
            )),
        )
        .unwrap();

    assert_eq!(
        graph.bytes(),
        format!("- DOING Parent\n  id:: {PARENT_ID}\n  - TODO Buy milk\n    id:: {NOTE_ID}\n"),
        "the id:: line stays under the promoted block, so its identity survives promotion"
    );

    let mut reloaded = graph.reload_from_disk();
    let tasks = reloaded.list(day(), true).unwrap();
    let promoted = tasks.iter().find(|task| task.title == "Buy milk").unwrap();
    assert_eq!(promoted.status, TaskMarker::Todo);
    assert_eq!(
        promoted.id(),
        &TaskId::from_stored(format!("id:{NOTE_ID}")),
        "the promoted task keeps the durable id of the note it was"
    );
}

#[test]
fn a_priority_after_the_marker_is_read_as_part_of_the_promoted_task() {
    let graph = Graph::with_note();
    let mut store = graph.open();
    let parent = store
        .list(day(), true)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Parent")
        .unwrap();
    store
        .edit(
            &parent,
            Change::Block(BlockEdit::Text(
                BlockAt {
                    index: 0,
                    text: "Note".to_owned(),
                },
                "TODO [#A] Buy milk".to_owned(),
            )),
        )
        .unwrap();
    assert_eq!(
        graph.bytes(),
        format!("- DOING Parent\n  id:: {PARENT_ID}\n  - TODO [#A] Buy milk\n")
    );

    let mut reloaded = graph.reload_from_disk();
    let tasks = reloaded.list(day(), true).unwrap();
    let promoted = tasks.iter().find(|task| task.title == "Buy milk").unwrap();
    assert_eq!(promoted.status, TaskMarker::Todo);
    assert_eq!(promoted.priority(), Some(Priority::A));
}

#[test]
fn a_bare_or_lowercase_marker_does_not_promote_a_plain_note() {
    // logseq-graph's documented rule: the marker has to be the whole first word, uppercase, and
    // followed by something that is not whitespace. A bare marker is a note whose first word is
    // the marker.
    for text in [
        "TODO",
        "TODO ",
        "todo Buy milk",
        "Todo Buy milk",
        "TODOS buy milk",
        "TODO:buy milk",
        "TODO-x",
        "x TODO Buy milk",
    ] {
        for shape in EDITS {
            let graph = Graph::with_note();
            let mut store = graph.open();
            let parent = store
                .list(day(), true)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Parent")
                .unwrap();
            store
                .edit(&parent, Change::Block(edit_of(shape, text)))
                .unwrap();
            drop(store);

            let mut reloaded = graph.reload_from_disk();
            let tasks = reloaded.list(day(), true).unwrap();
            assert_eq!(
                tasks.len(),
                1,
                "{text:?} via {shape:?}: still only the parent task"
            );
            let parent = &tasks[0];
            let entry = parent
                .outline()
                .iter()
                .find(|entry| entry.source().trim_end() == text.trim_end())
                .unwrap_or_else(|| panic!("{text:?} via {shape:?}: no outline entry"));
            assert_eq!(
                entry.task(),
                None,
                "{text:?} via {shape:?}: the block stays a note"
            );
        }
    }
}

#[test]
fn a_promoted_note_without_a_durable_id_gets_a_derived_identity() {
    let graph = Graph::with_note();
    let mut store = graph.open();
    let parent = store
        .list(day(), true)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Parent")
        .unwrap();
    store
        .edit(
            &parent,
            Change::Block(BlockEdit::Append("TODO Buy milk".to_owned())),
        )
        .unwrap();
    drop(store);

    let mut reloaded = graph.reload_from_disk();
    let tasks = reloaded.list(day(), true).unwrap();
    let promoted = tasks.iter().find(|task| task.title == "Buy milk").unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    assert!(
        promoted.id().to_string().starts_with("block:"),
        "without its own id:: the task is identified by the page, position and text hash"
    );
    assert_eq!(
        parent.outline().last().unwrap().task(),
        Some(promoted.id()),
        "the outline entry and the list row name the same derived task"
    );
}
