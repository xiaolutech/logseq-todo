use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use logseq_graph::domain::{PlanningKind, Priority, TaskMarker};
use tempfile::TempDir;

use super::*;
use crate::presentation::calendar_buckets;
use crate::tasks::test_support::assert_no_app_properties;
use crate::tasks::{Cadence, Change, DateKind, Horizon, Repeat, RepeatUnit, TaskSearch, View};

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn fixture() -> (TempDir, TaskStore, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();
    let file = pages.join("Studio.md");
    fs::write(
        &file,
        include_str!("../../../fixtures/demo/pages/Studio.md"),
    )
    .unwrap();
    let store = TaskStore::open_index(root, &tmp.path().join("index.sqlite")).unwrap();
    (tmp, store, file)
}

#[test]
fn an_unreadable_page_does_not_block_startup_or_other_page_updates() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();
    fs::write(pages.join("Good.md"), "- TODO Good\n").unwrap();
    fs::write(pages.join("Bad.md"), [0xff]).unwrap();
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    let good = PathBuf::from("pages/Good.md");
    let bad = PathBuf::from("pages/Bad.md");
    assert_eq!(store.list(date(1), false).unwrap()[0].title, "Good");
    assert_eq!(store.skipped_pages().collect::<Vec<_>>(), [&bad]);

    fs::write(root.join(&bad), "- TODO Repaired\n").unwrap();
    assert_eq!(
        store
            .reload_paths(date(1), std::slice::from_ref(&bad))
            .unwrap()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(store.skipped_pages().count(), 0);

    fs::write(root.join(&bad), [0xff]).unwrap();
    fs::write(root.join(&good), "- TODO Updated\n").unwrap();
    let tasks = store
        .reload_paths(date(1), &[bad.clone(), good])
        .unwrap()
        .unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Updated");
    assert_eq!(store.skipped_pages().collect::<Vec<_>>(), [&bad]);

    assert_eq!(store.list(date(1), true).unwrap().len(), 1);
    assert_eq!(store.skipped_pages().collect::<Vec<_>>(), [&bad]);
    fs::remove_file(root.join(&bad)).unwrap();
    assert!(store.reload_paths(date(1), &[bad]).unwrap().is_none());
    assert_eq!(store.skipped_pages().count(), 0);
}

#[test]
fn a_planning_stamp_keeps_its_start_time() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- TODO Timed\n  DEADLINE: <2026-12-01 Tue 10:30-11:00>\n",
    )
    .unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let deadline = tasks[0].planned(PlanningKind::Deadline).unwrap();
    assert_eq!(deadline.day, date(1));
    assert_eq!(deadline.time, Some((10, 30)));
    assert_eq!(tasks[0].date(PlanningKind::Deadline), Some(date(1)));
}

#[test]
fn folding_a_multiline_task_keeps_its_title_editable() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- DOING Parent\n  DEADLINE: <2026-12-01 Tue>\n  - Note\n",
    )
    .unwrap();
    for (collapsed, title, expected) in [
        (
            true,
            "Folded",
            "- DOING Folded\n  DEADLINE: <2026-12-01 Tue>\n  collapsed:: true\n  - Note\n",
        ),
        (
            false,
            "Unfolded",
            "- DOING Unfolded\n  DEADLINE: <2026-12-01 Tue>\n  - Note\n",
        ),
    ] {
        let tasks = store.list(date(1), true).unwrap();
        let parent = &tasks[0];
        store
            .edit(parent, Change::FoldBlock(parent.fold().clone(), collapsed))
            .unwrap();
        let tasks = store.list(date(1), false).unwrap();
        store.edit(&tasks[0], Change::Title(title.into())).unwrap();
        let tasks = store.list(date(1), false).unwrap();
        assert_eq!(tasks[0].title, title);
        assert_eq!(tasks[0].date(PlanningKind::Deadline), Some(date(1)));
        assert_eq!(tasks[0].fold().collapsed(), collapsed);
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    }
}

#[test]
fn expanding_cleans_legacy_fold_properties_without_adding_one_on_repeat() {
    let (_tmp, mut store, file) = fixture();
    let expected = "- DOING Parent\n  - Note\n";
    for source in [
        expected,
        "- DOING Parent\n  collapsed:: false\n  - Note\n",
        "- DOING Parent\n  collapsed:: true\n  - Note\n",
    ] {
        fs::write(&file, source).unwrap();
        for _ in 0..2 {
            let tasks = store.list(date(1), true).unwrap();
            store
                .edit(&tasks[0], Change::FoldBlock(tasks[0].fold().clone(), false))
                .unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), expected);
            assert!(!store.list(date(1), false).unwrap()[0].fold().collapsed());
        }
    }
}

#[test]
fn folds_plain_bullets_and_tasks_through_logseq_graph_and_reloads_them() {
    let (_tmp, mut store, file) = fixture();
    let source = "- DOING Parent\n  - Notes\n    - Leaf\n  - TODO Child\n    - TODO Grandchild\n";
    fs::write(&file, source).unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    assert!(!parent.fold().collapsed());
    store
        .edit(
            parent,
            Change::FoldBlock(parent.outline()[0].fold().clone(), true),
        )
        .unwrap();
    let tasks = store.list(date(1), false).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    assert!(parent.outline()[0].fold().collapsed());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        source.replace("  - Notes\n", "  - Notes\n    collapsed:: true\n")
    );
    store
        .edit(parent, Change::FoldBlock(parent.fold().clone(), true))
        .unwrap();
    let root = store.root().to_owned();
    drop(store);
    let mut store = TaskStore::open_at(&root, &_tmp.path().join("reopened.sqlite")).unwrap();
    let tasks = store.list(date(1), false).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    assert!(parent.fold().collapsed());
    assert!(parent.outline()[0].fold().collapsed());
    store
        .edit(parent, Change::FoldBlock(parent.fold().clone(), false))
        .unwrap();
    let tasks = store.list(date(1), false).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    assert!(!parent.fold().collapsed());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        source.replace("  - Notes\n", "  - Notes\n    collapsed:: true\n")
    );
    // A stale ephemeral fold target must never land on a newly inserted neighbour.
    let external = format!(
        "- Inserted externally\n{}",
        fs::read_to_string(&file).unwrap()
    );
    fs::write(&file, &external).unwrap();
    assert!(
        store
            .edit(
                parent,
                Change::FoldBlock(parent.outline()[0].fold().clone(), false)
            )
            .is_err()
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), external);
}

#[test]
fn searches_titles_pages_and_logseq_task_tags() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        file,
        "- TODO [#A] Review café #CLIENT #[[Design Team]] [[Not a tag]] `#code`\n  notes:: #not-a-tag\n  tags:: client, ops, [[Release Plan]]\n  - Child #child\n",
    )
    .unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let [task] = tasks.as_slice() else {
        panic!("expected one task")
    };
    assert!(TaskSearch::new("  VIE AFÉ ").matches(task));
    assert!(TaskSearch::new("STUDIO CAFÉ review").matches(task));
    assert!(TaskSearch::new(" ").matches(task));
    assert!(!TaskSearch::new("studio missing").matches(task));
    assert!(TaskSearch::new("release plan").matches(task));
    assert!(TaskSearch::new("studio #OPS").matches(task));
    assert_eq!(
        task.tags()
            .iter()
            .map(|tag| (tag.name.as_str(), tag.key.as_str()))
            .collect::<Vec<_>>(),
        [
            ("CLIENT", "client"),
            ("Design Team", "design team"),
            ("ops", "ops"),
            ("Release Plan", "release plan")
        ],
    );
}

#[test]
fn source_link_reuses_existing_id_and_encodes_graph_name() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Notes & + 中文");
    fs::create_dir_all(root.join("pages")).unwrap();
    let file = root.join("pages/Tasks.md");
    let source = "- TODO Original\n  id:: 61111111-1111-1111-1111-111111111111\n";
    fs::write(&file, source).unwrap();
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    let tasks = store.list(date(1), false).unwrap();

    assert_eq!(
        store.source_link(&tasks[0]).unwrap(),
        (
            "logseq://graph/Notes%20&%20+%20%E4%B8%AD%E6%96%87?block-id=61111111-1111-1111-1111-111111111111".into(),
            None,
        )
    );
    assert_eq!(fs::read_to_string(file).unwrap(), source);
}

#[test]
fn source_link_assigns_one_id_to_the_nested_task() {
    let (_tmp, mut store, file) = fixture();
    let source = "- Parent\n  - TODO Nested\n    custom:: keep\n    - Child\n- TODO Next\n";
    fs::write(&file, source).unwrap();
    let task = store
        .list(date(1), true)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Nested")
        .unwrap();

    let (url, assignment) = store.source_link(&task).unwrap();
    let id = url.strip_prefix("logseq://graph/graph?block-id=").unwrap();
    assert_eq!(Uuid::parse_str(id).unwrap().get_version_num(), 4);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!(
            "- Parent\n  - TODO Nested\n    custom:: keep\n    id:: {id}\n    - Child\n- TODO Next\n"
        )
    );
    let tasks = store.list(date(1), false).unwrap();
    let fresh = tasks.iter().find(|task| task.title == "Nested").unwrap();
    assert_eq!(&assignment.unwrap().id, fresh.id());
    assert_ne!(task.id(), fresh.id());
    assert_eq!(store.source_link(fresh).unwrap(), (url, None));
}

#[test]
fn source_link_uses_an_encoded_page_when_the_write_would_conflict() {
    let (_tmp, mut store, file) = fixture();
    let target = file.with_file_name("Project & Notes.md");
    fs::remove_file(file).unwrap();
    fs::write(&target, "- TODO Original\n").unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let external = "- TODO Replaced\n";
    fs::write(&target, external).unwrap();

    assert_eq!(
        store.source_link(&tasks[0]).unwrap(),
        (
            "logseq://graph/graph?page=Project%20%26%20Notes".into(),
            None
        )
    );
    assert_eq!(fs::read_to_string(target).unwrap(), external);
}

#[test]
fn source_link_surfaces_a_replacement_conflict_instead_of_opening_the_page() {
    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- TODO Original\n").unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let recovery = file.with_file_name(".logseq-graph-tmp-1.recovery");
    let error = store
        .source_link_with_id_write(&tasks[0], |_, _, _| {
            Err(WriteError::Source(SourceError::ReplacementConflict {
                path: file.clone(),
                recovery: recovery.clone(),
                sync_error: None,
            })
            .into())
        })
        .expect_err("the recovery path must reach the caller");
    assert!(matches!(
        error.downcast_ref::<WriteError>(),
        Some(WriteError::Source(SourceError::ReplacementConflict {
            recovery: path, ..
        })) if path == &recovery
    ));
}

#[test]
fn source_link_surfaces_an_overwritten_id_assignment() {
    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- TODO Original\n").unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let error = store
        .source_link_with_id_write(&tasks[0], |_, _, _| {
            Err(anyhow::Error::new(WriteError::OverwrittenAfterWrite {
                page: "Studio".into(),
                path: file.clone(),
            })
            .context("while assigning a source ID"))
        })
        .expect_err("do not open a fallback link after another writer changes the page");
    assert!(matches!(
        write_error(&error),
        Some(WriteError::OverwrittenAfterWrite { path, .. }) if path == &file
    ));
}

#[test]
fn source_link_leaves_a_malformed_existing_property_untouched() {
    let (_tmp, mut store, file) = fixture();
    let source = "- TODO Original\n  ID:: not-a-uuid\n";
    fs::write(&file, source).unwrap();
    let tasks = store.list(date(1), true).unwrap();
    assert_eq!(
        store.source_link(&tasks[0]).unwrap(),
        ("logseq://graph/graph?page=Studio".into(), None)
    );
    assert_eq!(fs::read_to_string(file).unwrap(), source);
}

#[test]
fn reports_nested_block_context_and_journal_date() {
    let (_tmp, mut store, _) = fixture();
    let journals = store.root().join("journals");
    fs::create_dir(&journals).unwrap();
    fs::write(
        journals.join("2026_12_01.md"),
        "- Design notes\n  - DOING [#B] Homepage\n    - TODO Share mockups\n",
    )
    .unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let nested = tasks
        .iter()
        .find(|task| task.title == "Share mockups")
        .unwrap();
    assert_eq!(nested.journal_date(), Some(date(1)));
    assert_eq!(nested.ancestors(), ["Design notes", "Homepage"]);
    assert_eq!(nested.block_position(), 3);
    let top = tasks
        .iter()
        .find(|task| task.title == "Send the homepage mockups")
        .unwrap();
    assert_eq!(top.page(), "Studio");
    assert_eq!(top.journal_date(), None);
    assert!(top.ancestors().is_empty());
    assert_eq!(top.block_position(), 1);
}

#[test]
fn preview_skips_directives_inside_closed_drawers() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        file,
        "- TODO Parent\n  - :LOGBOOK:\n    #+BEGIN_TIP\n    Hidden\n    #+END_TIP\n    :END:\n    After the drawer\n",
    )
    .unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let task = &tasks[0];
    assert_eq!(task.children()[0].text(), "After the drawer");
    assert_eq!(task.outline()[0].bullet().text(), "After the drawer");
}

#[test]
fn previews_preserve_source_indentation_after_bare_bullets() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        file,
        "- TODO Parent\n  -\n    #+BEGIN_SRC rust\n      indented\n    #+END_SRC\n",
    )
    .unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let task = &tasks[0];
    let source = "#+BEGIN_SRC rust\n  indented\n#+END_SRC";
    assert_eq!(task.children()[0].text(), source);
    assert_eq!(task.outline()[0].bullet().text(), source);
}

#[test]
fn previews_nested_bullets_without_repeating_nested_tasks() {
    let (_tmp, mut store, file) = fixture();
    let source = concat!(
        "- TODO Ship the release\n",
        "  id:: 11111111-1111-1111-1111-111111111111\n",
        "  - Write the notes\n",
        "    - Only under the notes bullet\n",
        "  - owner:: Studio\n",
        "  - TODO Tag the build\n",
        "    id:: 22222222-2222-2222-2222-222222222222\n",
        "    - Only under the child task\n",
        "  - Announce it\n",
        "    - With a screenshot\n",
        "  - logseq.order-list-type:: number\n",
        "  - 12:: Draft\n",
        "  - :warning: Confirm the venue\n",
        "  - :LOGBOOK:\n",
        "    CLOCK: [2026-12-01 Tue 10:00:00]\n",
        "    :END:\n",
        "    After the drawer\n",
        "  - :build.notes:\n",
        "    :status: archived\n",
        "    :END:\n",
        "    Confirm the venue\n",
    );
    fs::write(&file, source).unwrap();
    let tasks = store.list(date(1), true).unwrap();
    fn preview(task: &Task) -> Vec<(&str, u32)> {
        task.children()
            .iter()
            .map(|child| (child.text(), child.level()))
            .collect()
    }
    let parent = tasks
        .iter()
        .find(|task| task.title == "Ship the release")
        .unwrap();
    assert_eq!(
        preview(parent),
        [
            ("Write the notes", 1),
            ("Only under the notes bullet", 2),
            ("Announce it", 1),
            ("With a screenshot", 2),
            ("12:: Draft", 1),
            (":warning: Confirm the venue", 1),
            ("After the drawer", 1),
            ("Confirm the venue", 1),
        ]
    );
    // A nested task has a row of its own, so its parent does not repeat it; its own bullets still
    // preview under its own row.
    let child = tasks
        .iter()
        .find(|task| task.title == "Tag the build")
        .unwrap();
    assert_eq!(preview(child), [("Only under the child task", 1)]);
    let outline = parent.outline();
    assert_eq!(outline[2].task(), Some(child.id()));
    assert_eq!(outline[2].bullet().level(), 1);
    assert_eq!(outline[3].bullet().text(), "Announce it");
    assert_eq!(
        child.outline()[0].bullet().text(),
        "Only under the child task"
    );
    // Cached pages retain the same task references and source order.
    let cached = store.list(date(1), false).unwrap();
    let cached_parent = cached
        .iter()
        .find(|task| task.title == "Ship the release")
        .unwrap();
    assert_eq!(cached_parent.outline(), outline);
    assert!(parent.ancestors().is_empty());
    // Neither task carries an ephemeral selector, so the page cache falls back to the graph
    // revision; a rewrite must still invalidate it.
    fs::write(&file, format!("{source}  - One more step\n")).unwrap();
    let refreshed = store.list(date(1), true).unwrap();
    let parent = refreshed
        .iter()
        .find(|task| task.title == "Ship the release")
        .unwrap();
    assert_eq!(preview(parent).last(), Some(&("One more step", 1u32)));
    assert_eq!(
        parent.outline().last().unwrap().bullet().text(),
        "One more step"
    );
}

#[test]
fn reloads_external_edits_renames_and_deletions_but_not_own_writes() {
    let (_tmp, mut store, file) = fixture();
    let today = date(1);
    // The watcher reports paths relative to the root with the platform's separator.
    let original = Path::new("pages").join("Studio.md");
    let renamed = Path::new("pages").join("Renamed.md");
    let tasks = store.list(today, false).unwrap();
    store.edit(&tasks[0], Change::Priority(None)).unwrap();
    assert!(
        store
            .reload_paths(today, std::slice::from_ref(&original))
            .unwrap()
            .is_none()
    );
    fs::write(&file, "- TODO External edit\n").unwrap();
    let tasks = store
        .reload_paths(today, std::slice::from_ref(&original))
        .unwrap()
        .unwrap();
    assert_eq!(tasks[0].title, "External edit");
    fs::rename(&file, store.root().join(&renamed)).unwrap();
    let tasks = store
        .reload_paths(today, &[renamed.clone(), original])
        .unwrap()
        .unwrap();
    assert_eq!(tasks[0].page(), "Renamed");
    fs::remove_file(store.root().join(&renamed)).unwrap();
    assert!(
        store
            .reload_paths(today, &[renamed])
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn classifies_dates_and_keeps_terminal_tasks_in_status_views() {
    let (_tmp, mut store, _) = fixture();
    let tasks = store.list(date(1), false).unwrap();
    let titles = |view: View| {
        tasks
            .iter()
            .filter(|task| view.includes(task, date(1), crate::tasks::Horizon::default()))
            .map(|task| task.title.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles(View::Today),
        [
            "Send the homepage mockups",
            "Review the onboarding copy",
            "Water the studio plants",
            "Book a room for the design review",
        ]
    );
    assert_eq!(titles(View::Overdue), ["Book a room for the design review"]);
    assert_eq!(titles(View::Upcoming), ["Outline next week's sprint"]);
    assert_eq!(
        titles(View::Status(TaskMarker::Done)),
        ["Set up the shared project board"]
    );
}

#[test]
fn batches_mixed_breadcrumb_cache_hits_and_misses() {
    let (_tmp, mut store, _) = fixture();
    let pages = store.root().join("pages");
    fs::write(
        pages.join("One.md"),
        "- Project one\n  - TODO [#A] Parent task\n    - Notes\n      - DOING First leaf\n",
    )
    .unwrap();
    store.list(date(1), true).unwrap();

    fs::write(
        pages.join("Two.md"),
        "- Project two\n  - TODO Second leaf\n",
    )
    .unwrap();
    let tasks = store
        .reload_paths(date(1), &[PathBuf::from("pages/Two.md")])
        .unwrap()
        .unwrap();
    let ancestors = |title: &str| {
        tasks
            .iter()
            .find(|task| task.title == title)
            .unwrap()
            .ancestors()
    };
    assert_eq!(
        ancestors("First leaf"),
        ["Project one", "Parent task", "Notes"]
    );
    assert_eq!(ancestors("Second leaf"), ["Project two"]);
}

#[test]
fn external_parent_rewrite_refreshes_context_for_unchanged_task_text() {
    let (_tmp, mut store, _) = fixture();
    for (page, property) in [
        ("Durable", "    id:: 61111111-1111-1111-1111-111111111111\n"),
        ("Ephemeral", ""),
    ] {
        let path = PathBuf::from(format!("pages/{page}.md"));
        let file = store.root().join(&path);
        fs::write(&file, format!("- Original\n  - TODO {page}\n{property}")).unwrap();
        store.list(date(1), true).unwrap();
        fs::write(&file, format!("- Revised\n  - TODO {page}\n{property}")).unwrap();
        let tasks = store.reload_paths(date(1), &[path]).unwrap().unwrap();
        let task = tasks.iter().find(|task| task.title == page).unwrap();
        assert_eq!(task.ancestors(), ["Revised"]);
    }
}

#[test]
fn refresh_reuses_only_unchanged_task_outlines() {
    let (_tmp, mut store, _) = fixture();
    let one = PathBuf::from("pages/One.md");
    let two = PathBuf::from("pages/Two.md");
    fs::write(store.root().join(&one), "- TODO One\n  - Before\n").unwrap();
    fs::write(store.root().join(&two), "- TODO Two\n  - Untouched\n").unwrap();
    let before = store.list(date(1), true).unwrap();
    fs::write(store.root().join(&one), "- TODO One\n  - After\n").unwrap();
    let after = store.reload_paths(date(1), &[one]).unwrap().unwrap();
    let find = |tasks: &[Task], title| {
        tasks
            .iter()
            .find(|task| task.title == title)
            .unwrap()
            .outline
            .clone()
    };
    assert!(!std::sync::Arc::ptr_eq(
        &find(&before, "One"),
        &find(&after, "One")
    ));
    assert!(std::sync::Arc::ptr_eq(
        &find(&before, "Two"),
        &find(&after, "Two")
    ));
}

#[test]
fn groups_status_spellings_without_rewriting_existing_markers() {
    let (_tmp, mut store, file) = fixture();
    let before = format!(
        "{}- WAITING Waiting too\n- CANCELED Canceled here\n- CANCELLED Also canceled\n",
        fs::read_to_string(&file).unwrap(),
    );
    fs::write(&file, &before).unwrap();
    let tasks = store.list(date(1), true).unwrap();
    for (marker, label, spellings) in [
        (
            TaskMarker::Waiting,
            "WAITING",
            [TaskMarker::Wait, TaskMarker::Waiting],
        ),
        (
            TaskMarker::Canceled,
            "CANCELED",
            [TaskMarker::Canceled, TaskMarker::Cancelled],
        ),
    ] {
        let view = View::Status(marker);
        assert_eq!(view.label(), label);
        let matched = tasks
            .iter()
            .filter(|task| view.includes(task, date(1), crate::tasks::Horizon::default()))
            .collect::<Vec<_>>();
        assert_eq!(matched.len(), 2);
        for spelling in spellings {
            let task = matched.iter().find(|task| task.status == spelling).unwrap();
            store.edit(task, Change::Status(marker)).unwrap();
        }
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);

    let task = tasks
        .iter()
        .find(|task| task.title == "Water the studio plants")
        .unwrap();
    store
        .edit(task, Change::Status(TaskMarker::Waiting))
        .unwrap();
    let tasks = store.list(date(1), false).unwrap();
    let task = tasks
        .iter()
        .find(|task| task.title == "Water the studio plants")
        .unwrap();
    assert_eq!(task.status, TaskMarker::Waiting);
    store
        .edit(task, Change::Status(TaskMarker::Canceled))
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        before.replace("TODO [#C] Water", "CANCELED [#C] Water"),
    );
}

#[test]
fn writes_text_and_status_and_reloads_selectors_for_idless_tasks() {
    let (_tmp, mut store, file) = fixture();
    let before = fs::read_to_string(&file).unwrap().replace(
        "DEADLINE: <2026-12-01 Tue 10:00-11:00>",
        "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n  owner:: Studio\n  - Keep this child",
    );
    fs::write(&file, &before).unwrap();
    store.list(date(1), true).unwrap();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title.contains("homepage mockups"))
            .unwrap()
    };
    for change in [
        Change::Status(TaskMarker::Now),
        Change::Title("Share the homepage mockups 文案".into()),
        Change::Status(TaskMarker::Doing),
        Change::Complete,
    ] {
        let task = find(&mut store);
        let updates_details = matches!(&change, Change::Status(TaskMarker::Doing));
        store.edit(&task, change).unwrap();
        if updates_details {
            let updated = find(&mut store);
            assert_eq!(updated.status, TaskMarker::Doing);
            assert_eq!(updated.title, "Share the homepage mockups 文案");
        }
    }
    let content = fs::read_to_string(file).unwrap();
    assert_eq!(find(&mut store).title, "Share the homepage mockups 文案");
    assert_eq!(
        content,
        before.replace(
            "TODO [#A] Send the homepage mockups",
            "DONE [#A] Share the homepage mockups 文案",
        )
    );
}

#[test]
fn writes_multiple_lines_of_text_without_touching_existing_fields() {
    let (_tmp, mut store, file) = fixture();
    let before = fs::read_to_string(&file).unwrap();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Send the homepage mockups")
            .unwrap()
    };
    let task = find(&mut store);
    store
        .edit(
            &task,
            Change::Title("Send the homepage mockups\nReview the Chinese copy".into()),
        )
        .unwrap();
    assert_eq!(
        find(&mut store).editable_text(),
        "Send the homepage mockups\nReview the Chinese copy"
    );
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        before.replace(
            "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n",
            "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n  Review the Chinese copy\n"
        )
    );
}

#[test]
fn writes_priority_and_planning_days_without_rewriting_the_repeater() {
    let (_tmp, mut store, file) = fixture();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap()
    };
    for change in [
        Change::Priority(Some(Priority::A)),
        Change::Planning(PlanningKind::Scheduled, NaiveDate::from_ymd_opt(2027, 3, 5)),
        Change::Planning(PlanningKind::Deadline, Some(date(6))),
        Change::Planning(PlanningKind::Deadline, None),
    ] {
        let task = find(&mut store);
        store.edit(&task, change).unwrap();
    }
    let after = find(&mut store);
    assert_eq!(after.priority(), Some(Priority::A));
    assert_eq!(after.date(PlanningKind::Deadline), None);
    assert_eq!(
        after.date(PlanningKind::Scheduled),
        NaiveDate::from_ymd_opt(2027, 3, 5)
    );
    assert!(
        fs::read_to_string(file)
            .unwrap()
            .contains("SCHEDULED: <2027-03-05 Fri .+1w>")
    );
}

#[test]
fn clears_priority_without_changing_the_status_or_title() {
    let (_tmp, mut store, file) = fixture();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Send the homepage mockups")
            .unwrap()
    };
    let before = find(&mut store);
    assert_eq!(before.priority(), Some(Priority::A));
    store.edit(&before, Change::Priority(None)).unwrap();
    let after = find(&mut store);
    assert_eq!(after.priority(), None);
    assert_eq!(after.status, before.status);
    assert!(
        fs::read_to_string(file)
            .unwrap()
            .starts_with("- TODO Send the homepage mockups\n")
    );
}

#[test]
fn refuses_to_overwrite_an_external_edit_or_add_priority() {
    let (_tmp, mut store, file) = fixture();
    let task = store
        .list(date(1), false)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Book a room for the design review")
        .unwrap();
    let before = fs::read_to_string(&file).unwrap();
    let error = store
        .edit(&task, Change::Title("[#A] Book the main room".into()))
        .unwrap_err();
    assert!(error.to_string().contains("Change priority or dates"));
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    let external = before.replace("Book a room", "Reserve a room");
    fs::write(&file, &external).unwrap();
    assert!(
        store
            .edit(&task, Change::Title("Book the main room".into()))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), external);
}

#[test]
fn advances_a_repeater_and_undo_restores_the_written_occurrence() {
    let (_tmp, mut store, file) = fixture();
    let before = "- DOING Water the studio plants\n  SCHEDULED: <2026-12-01 Tue +1w>\n";
    fs::write(&file, before).unwrap();
    let task = store.list(date(1), true).unwrap().remove(0);
    let undo = store
        .edit(&task, Change::Status(TaskMarker::Done))
        .unwrap()
        .unwrap();
    let task = store.list(date(1), false).unwrap().remove(0);
    assert_eq!(task.status, TaskMarker::Todo);
    assert_eq!(task.date(PlanningKind::Scheduled), Some(date(8)));
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("* State \"DONE\" from \"DOING\"")
    );
    store.edit(&task, Change::Undo(Box::new(undo))).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), before);
}

#[test]
fn completing_closes_the_clock_and_unchecking_respects_preferred_workflow() {
    let (_tmp, mut store, file) = fixture();
    let before = "- DOING Review\n  :LOGBOOK:\n  CLOCK: [2000-01-01 Sat 00:00:00]\n  :END:\n";
    fs::write(&file, before).unwrap();
    let task = store.list(date(1), true).unwrap().remove(0);
    store.edit(&task, Change::Complete).unwrap();
    let done = store.list(date(1), false).unwrap().remove(0);
    assert_eq!(done.status, TaskMarker::Done);
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.contains("CLOCK: [2000-01-01 Sat 00:00:00]--["));
    assert!(content.contains("] =>  "));
    assert!(!content.contains("* State"));
    let logseq = store.root().join("logseq");
    fs::create_dir(&logseq).unwrap();
    fs::write(logseq.join("config.edn"), "{:preferred-workflow :todo}").unwrap();
    store.edit(&done, Change::Complete).unwrap();
    let todo = store.list(date(1), false).unwrap().remove(0);
    assert_eq!(todo.status, TaskMarker::Todo);
    store.edit(&todo, Change::Complete).unwrap();
    fs::write(
        logseq.join("config.edn"),
        "{:nested {:preferred-workflow :todo}\n :preferred-workflow :now}",
    )
    .unwrap();
    let done = store.list(date(1), true).unwrap().remove(0);
    store.edit(&done, Change::Complete).unwrap();
    assert_eq!(
        store.list(date(1), false).unwrap()[0].status,
        TaskMarker::Later
    );
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        content.replacen("DONE", "LATER", 1)
    );
}

#[test]
fn reopening_uses_the_graph_workflow() {
    let (_tmp, mut store, file) = fixture();
    let logseq = store.root().join("logseq");
    fs::create_dir(&logseq).unwrap();
    let mut markers = Vec::new();
    for (config, workflow) in [
        ("{}", PreferredWorkflow::Now),
        (r#"{:preferred-workflow "now"}"#, PreferredWorkflow::Now),
        ("{:preferred-workflow :now}", PreferredWorkflow::Now),
        ("{:preferred-workflow :todo}", PreferredWorkflow::Todo),
    ] {
        fs::write(logseq.join("config.edn"), config).unwrap();
        assert_eq!(store.preferred_workflow().unwrap(), workflow);
        fs::write(&file, "- DONE Finished\n- CANCELED Canceled\n").unwrap();
        for task in store.list(date(1), true).unwrap() {
            store.edit(&task, Change::Complete).unwrap();
        }
        markers.push(
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .map(|task| task.status)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(
        markers,
        [
            [TaskMarker::Later; 2],
            [TaskMarker::Later; 2],
            [TaskMarker::Later; 2],
            [TaskMarker::Todo; 2],
        ]
    );
}

#[test]
fn mcp_rejects_task_content_before_any_write() {
    let (_tmp, mut store, file) = fixture();
    for source in [
        "- DOING Parent\n",
        "- DOING Parent\n  id:: 61111111-1111-1111-1111-111111111111\n",
    ] {
        fs::write(&file, source).unwrap();
        let id = store.list(date(1), true).unwrap()[0].reference_id();
        let mut invalid: Vec<String> = TaskMarker::ALL
            .into_iter()
            .map(|marker| format!("{} Injected task", marker.as_str()))
            .collect();
        invalid.push("source:: caller".into());
        for text in invalid {
            assert!(store.append_child(&id, &text, date(1)).is_err(), "{text:?}");
            assert_eq!(fs::read_to_string(&file).unwrap(), source);
        }
    }
}

#[test]
fn mcp_append_child_writes_the_note_and_no_bookkeeping() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- TODO Track work\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();
    let id = store.list(date(1), true).unwrap()[0].id().to_string();

    let first = store.append_child(&id, "halfway there", date(1)).unwrap();
    let source = fs::read_to_string(&file).unwrap();
    assert!(source.contains("- halfway there"), "{source}");
    assert!(!source.contains("source::"), "{source}");
    assert!(!source.contains("op::"), "{source}");
    assert_eq!(store.list(date(1), false).unwrap()[0].outline().len(), 1);

    // Nothing in the graph remembers the first note, so a second call is a second note.
    let second = store.append_child(&id, "halfway there", date(1)).unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(store.list(date(1), false).unwrap()[0].outline().len(), 2);
}

#[test]
fn mcp_references_to_identical_tasks_survive_a_neighbours_write_and_a_deleted_one_names_nothing() {
    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- DOING Same\n- DOING Same\n- DOING Same\n").unwrap();
    let before = store.list(date(1), true).unwrap();
    let references: Vec<_> = before.iter().map(Task::reference_id).collect();

    // The three tasks read alike, but none of them moved: each keeps its place and the id it was
    // read with, so a reference an agent holds keeps working while it writes to its neighbours.
    store
        .append_child(&references[0], "First progress", date(1))
        .unwrap();
    store
        .append_child(&references[1], "Second progress", date(1))
        .unwrap();
    let after = store.list(date(1), false).unwrap();
    assert_eq!(after[0].outline()[0].bullet().text(), "First progress");
    assert_eq!(after[1].outline()[0].bullet().text(), "Second progress");
    assert!(after[2].outline().is_empty());

    // Deleting one of three identical tasks is the case no reading can resolve: which one went
    // cannot be read from their text, so every id they held expires instead of being reassigned.
    fs::write(&file, "- DOING Same\n- DOING Same\n").unwrap();
    let shrunk = store.list(date(1), true).unwrap();
    for reference in &references {
        assert!(
            shrunk.iter().all(|task| task.reference_id() != *reference),
            "a twin's id was handed to a survivor: {reference} is still live"
        );
    }
    let written = fs::read_to_string(&file).unwrap();
    for reference in &references {
        assert!(
            store
                .append_child(reference, "Stale progress", date(1))
                .is_err(),
            "{reference} still names a block"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), written);
    }
}

#[test]
fn mcp_graph_fact_reads_answer_pages_backlinks_and_block_refs() {
    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- [[Target]] refers here\n- TODO Work\n  id:: 62222222-2222-4222-8222-222222222222\n",
    )
    .unwrap();
    fs::write(file.parent().unwrap().join("Target.md"), "- target\n").unwrap();
    store.list(date(1), true).unwrap();

    let pages = store.pages().unwrap();
    assert!(pages.iter().any(|page| page.name == "Target"));
    assert!(
        store
            .backlinks("Target")
            .unwrap()
            .iter()
            .any(|link| link.page == "Studio")
    );
    let resolved = store
        .resolve_ref("62222222-2222-4222-8222-222222222222")
        .unwrap();
    assert_eq!(resolved["status"], "found");
    assert_eq!(resolved["page"], "Studio");
}

#[test]
fn a_sibling_reorder_keeps_each_tasks_own_context() {
    // Reordering two tasks leaves every block's own text unchanged, so the graph keeps their
    // identities. The page cache must still not serve one task's children under another: its keys
    // are preorders, and a reorder moves them.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    fs::create_dir_all(root.join("pages")).unwrap();
    let file = root.join("pages").join("Swap.md");
    fs::write(
        &file,
        "- TODO alpha\n  - note A\n- TODO beta\n  - note B\n- TODO gamma\n  - note C\n",
    )
    .unwrap();
    let mut store = TaskStore::open_index(root, &tmp.path().join("index.sqlite")).unwrap();

    let children = |task: &Task| -> Vec<String> {
        task.children()
            .iter()
            .map(|child| child.text().to_owned())
            .collect()
    };
    let expected = |title: &str| match title {
        "alpha" => vec!["note A".to_owned()],
        "beta" => vec!["note B".to_owned()],
        "gamma" => vec!["note C".to_owned()],
        other => panic!("unexpected task {other}"),
    };
    for task in store.list(date(1), true).unwrap() {
        assert_eq!(
            children(&task),
            expected(&task.title),
            "before: {task:?}",
            task = task.title
        );
    }

    // An external reorder: alpha stays first, so the first task's identity — and any marker derived
    // from it — is unchanged.
    fs::write(
        &file,
        "- TODO alpha\n  - note A\n- TODO gamma\n  - note C\n- TODO beta\n  - note B\n",
    )
    .unwrap();
    for task in store.list(date(1), true).unwrap() {
        assert_eq!(
            children(&task),
            expected(&task.title),
            "{} shows another task's children",
            task.title
        );
    }
}

#[test]
fn a_written_repeater_reads_as_parts_and_writes_through_the_store() {
    let (_tmp, mut store, file) = fixture();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap()
    };
    let task = find(&mut store);
    let planned = task.planned(PlanningKind::Scheduled).unwrap();
    assert_eq!(
        planned.repeat,
        Some(Repeat::new(Cadence::UntilFuture, 1, RepeatUnit::Week)),
        "the demo fixture repeats weekly, skipping missed occurrences"
    );

    // Set a different rhythm on the field that already carries one.
    let task = find(&mut store);
    store
        .edit(
            &task,
            Change::Repeat(
                PlanningKind::Scheduled,
                Some(Repeat::new(Cadence::Once, 3, RepeatUnit::Day)),
            ),
        )
        .unwrap();
    let task = find(&mut store);
    assert_eq!(
        task.planned(PlanningKind::Scheduled).unwrap().repeat,
        Some(Repeat::new(Cadence::Once, 3, RepeatUnit::Day))
    );
    // The day and the rest of the stamp are untouched.
    assert_eq!(task.planned(PlanningKind::Scheduled).unwrap().day, date(1));
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("SCHEDULED: <2026-12-01 Tue +3d>")
    );

    // Clear it, and the task stops repeating without losing its date.
    let task = find(&mut store);
    store
        .edit(&task, Change::Repeat(PlanningKind::Scheduled, None))
        .unwrap();
    let task = find(&mut store);
    let planned = task.planned(PlanningKind::Scheduled).unwrap();
    assert_eq!(planned.repeat, None);
    assert_eq!(planned.day, date(1));
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("SCHEDULED: <2026-12-01 Tue>")
    );
}

#[test]
fn a_repeat_without_a_stamp_is_reported_rather_than_inventing_a_date() {
    let (_tmp, mut store, file) = fixture();
    let before = fs::read_to_string(&file).unwrap();
    let task = store
        .list(date(1), false)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Outline next week's sprint")
        .unwrap();
    // This task has a plan but no deadline, so the deadline is the field without a stamp.
    let error = store
        .edit(
            &task,
            Change::Repeat(
                PlanningKind::Deadline,
                Some(Repeat::new(Cadence::Once, 1, RepeatUnit::Week)),
            ),
        )
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<TaskEditError>(),
        Some(TaskEditError::RepeatNeedsDate)
    ));
    assert_eq!(fs::read_to_string(file).unwrap(), before);
}

#[test]
fn a_completed_daily_repeat_returns_to_today_only_on_its_next_due_day() {
    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- TODO Daily\n  SCHEDULED: <2026-12-01 Tue .+1d>\n").unwrap();
    let today = date(1);
    let tomorrow = date(2);
    let horizon = Horizon::default();
    let task = store.list(today, true).unwrap().remove(0);
    assert!(View::Today.includes(&task, today, horizon));

    let now = TaskTime::new(JournalDate::new(2026, 12, 1).unwrap(), 12, 0, 0).unwrap();
    store
        .edit_with_time(&task, Change::Complete, Some(now))
        .unwrap();
    let task = store.list(today, false).unwrap().remove(0);
    assert_eq!(task.status, TaskMarker::Todo);
    assert_eq!(task.effective_date(), Some(tomorrow));
    assert!(
        !View::Today.includes(&task, today, horizon),
        "next occurrence still shows in {:?}",
        crate::presentation::task_group(View::Today, &task, today, horizon),
    );
    assert!(View::Upcoming.includes(&task, today, horizon));
    assert!(View::Today.includes(&task, tomorrow, horizon));
}

#[test]
fn completing_a_repeating_task_advances_it_and_completing_it_again_advances_once_more() {
    let (_tmp, mut store, file) = fixture();
    let find = |store: &mut TaskStore| {
        store
            .list(date(1), true)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap()
    };
    for (completed, next, stamp) in [
        (1, 8, "SCHEDULED: <2026-12-08 Tue .+1w>"),
        (8, 15, "SCHEDULED: <2026-12-15 Tue .+1w>"),
    ] {
        let task = find(&mut store);
        let day = JournalDate::new(2026, 12, completed).unwrap();
        let now = TaskTime::new(day, 12, 0, 0).unwrap();
        store
            .edit_with_time(&task, Change::Complete, Some(now))
            .unwrap();
        let task = find(&mut store);
        assert_eq!(task.status, TaskMarker::Todo);
        let planned = task.planned(PlanningKind::Scheduled).unwrap();
        assert_eq!(planned.day, date(next));
        assert_eq!(
            planned.repeat,
            Some(Repeat::new(Cadence::UntilFuture, 1, RepeatUnit::Week)),
            "advancing keeps the repeater"
        );
        assert!(fs::read_to_string(&file).unwrap().contains(stamp));
    }
}

#[test]
fn outliner_edits_survive_changes_to_other_pages() {
    use crate::tasks::{BlockAt, BlockEdit};

    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- DOING Parent\n  - Note\n").unwrap();
    store.list(date(1), true).unwrap();
    fs::write(file.with_file_name("Other.md"), "- TODO Elsewhere\n").unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    let at = BlockAt {
        index: 0,
        text: "Note".to_owned(),
    };
    store
        .edit(
            parent,
            Change::Block(BlockEdit::Text(at, "Mine".to_owned())),
        )
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - Mine\n"
    );

    let tasks = store.list(date(1), true).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    fs::write(file.with_file_name("Other.md"), "- TODO Elsewhere, again\n").unwrap();
    fs::write(&file, "- DOING Parent\n  - Mine, from Logseq\n").unwrap();
    let at = BlockAt {
        index: 0,
        text: "Mine".to_owned(),
    };
    assert!(
        store
            .edit(
                parent,
                Change::Block(BlockEdit::Text(at, "Again".to_owned()))
            )
            .is_err(),
        "a change on disk not yet indexed is not overwritten"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - Mine, from Logseq\n"
    );
}

#[test]
fn outliner_edits_refuse_hidden_children_and_outside_changes() {
    use crate::tasks::{BlockAt, BlockEdit};

    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- DOING Parent\n  - Note\n    -\n  - Other\n").unwrap();
    let tasks = store.list(date(1), true).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    let at = |index, text: &str| BlockAt {
        index,
        text: text.to_owned(),
    };
    assert!(
        store
            .edit(parent, Change::Block(BlockEdit::Remove(at(0, "Note"))))
            .is_err(),
        "a note whose children are hidden from the outline is not deleted"
    );
    fs::write(
        &file,
        "- DOING Parent\n  - Note\n    -\n  - Other, from Logseq\n",
    )
    .unwrap();
    assert!(
        store
            .edit(
                parent,
                Change::Block(BlockEdit::Text(at(1, "Other"), "Mine".to_owned()))
            )
            .is_err(),
        "a page changed since it was read is not overwritten"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - Note\n    -\n  - Other, from Logseq\n"
    );
}

#[test]
fn outliner_text_edit_keeps_the_block_properties() {
    use crate::tasks::{BlockAt, BlockEdit};

    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- DOING Parent\n  - Note\n    source:: [[Book]]\n    collapsed:: true\n    - Child\n",
    )
    .unwrap();
    store.list(date(1), true).unwrap();
    let tasks = store.list(date(1), false).unwrap();
    let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
    let at = BlockAt {
        index: 0,
        text: "Note".to_owned(),
    };
    store
        .edit(
            parent,
            Change::Block(BlockEdit::Text(at, "Note  with  spaces".to_owned())),
        )
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - Note  with  spaces\n    source:: [[Book]]\n    collapsed:: true\n    - Child\n"
    );
}

#[test]
fn outliner_edits_write_notes_under_the_task() {
    use crate::tasks::{BlockAt, BlockEdit};

    let (_tmp, mut store, file) = fixture();
    fs::write(
        &file,
        "- DOING Parent\n  - First\n    id:: 6571b3d2-0000-4000-8000-000000000001\n  - Second\n",
    )
    .unwrap();
    store.list(date(1), true).unwrap();
    let mut edit = |edit: BlockEdit| {
        let tasks = store.list(date(1), false).unwrap();
        let parent = tasks.iter().find(|task| task.title == "Parent").unwrap();
        store.edit(parent, Change::Block(edit))
    };
    let at = |index, text: &str| BlockAt {
        index,
        text: text.to_owned(),
    };
    edit(BlockEdit::Text(at(0, "First"), "First, edited".to_owned())).unwrap();
    edit(BlockEdit::InsertAfter(
        at(0, "First, edited"),
        "Between".to_owned(),
    ))
    .unwrap();
    edit(BlockEdit::Indent(at(1, "Between"))).unwrap();
    edit(BlockEdit::Append("TODO Last".to_owned())).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - First, edited\n    id:: 6571b3d2-0000-4000-8000-000000000001\n    - Between\n  - Second\n  - TODO Last\n"
    );
    assert!(
        edit(BlockEdit::Remove(at(0, "First, edited"))).is_err(),
        "a block with children is not deleted by an empty backspace"
    );
    assert!(
        edit(BlockEdit::Text(at(2, "Changed meanwhile"), "x".to_owned())).is_err(),
        "a block read with other text is stale"
    );
    edit(BlockEdit::Outdent(at(1, "Between"))).unwrap();
    edit(BlockEdit::Remove(at(1, "Between"))).unwrap();
    assert!(edit(BlockEdit::Outdent(at(1, "Second"))).is_err());
    let tasks = store.list(date(1), false).unwrap();
    assert!(tasks.iter().any(|task| task.title == "Last"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- DOING Parent\n  - First, edited\n    id:: 6571b3d2-0000-4000-8000-000000000001\n  - Second\n  - TODO Last\n"
    );
}

#[test]
fn an_idless_task_can_be_edited_through_every_store_path_without_a_property_write() {
    let (_tmp, mut store, file) = fixture();
    let source = "- TODO Ship release\n  - Draft notes\n";
    fs::write(&file, source).unwrap();
    assert_no_app_properties(store.root());

    let find = |store: &mut TaskStore| {
        store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title_text().starts_with("Ship"))
            .unwrap()
    };
    let mut last_reference = store.list(date(1), true).unwrap()[0].reference_id();
    for (change, expected) in [
        (
            Change::Status(TaskMarker::Later),
            "- LATER Ship release\n  - Draft notes\n",
        ),
        (
            Change::Priority(Some(Priority::A)),
            "- LATER [#A] Ship release\n  - Draft notes\n",
        ),
        (
            Change::Planning(PlanningKind::Scheduled, Some(date(5))),
            "- LATER [#A] Ship release\n  SCHEDULED: <2026-12-05 Sat>\n  - Draft notes\n",
        ),
    ] {
        let task = find(&mut store);
        assert!(task.id().as_ref().starts_with("block:"));
        assert!(task.reference_id().starts_with("ephemeral:"));
        store.edit(&task, change).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
        assert_no_app_properties(store.root());
        let refreshed = store.refresh_reference(&task, date(1)).unwrap();
        assert_eq!(store.resolve_id(&last_reference), refreshed);
        last_reference = refreshed;
    }

    // A title edit changes the block's own text, so the old ephemeral reference expires and is
    // not remapped: callers re-list instead of guessing that a block at the old position is the
    // same one.
    let task = find(&mut store);
    let before_title = task.reference_id();
    store
        .edit(&task, Change::Title("Ship the release".into()))
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- LATER [#A] Ship the release\n  SCHEDULED: <2026-12-05 Sat>\n  - Draft notes\n"
    );
    assert_no_app_properties(store.root());
    let renamed = find(&mut store);
    assert!(renamed.reference_id().starts_with("ephemeral:"));
    assert_ne!(renamed.reference_id(), before_title);
    assert!(
        !store
            .list(date(1), false)
            .unwrap()
            .iter()
            .any(|task| task.reference_id() == before_title)
    );
    let before_stale_write = fs::read_to_string(&file).unwrap();
    assert!(
        store
            .append_child(&before_title, "stale note", date(1))
            .unwrap_err()
            .downcast_ref::<StaleReference>()
            .is_some(),
        "a title edit must expire the old reference for append_child"
    );
    assert!(
        store
            .create_task(
                NewTaskParent::Task(&before_title),
                "Stale child",
                TaskMarker::Todo,
                date(1),
            )
            .err()
            .expect("create_task with a stale parent must fail")
            .downcast_ref::<StaleReference>()
            .is_some(),
        "a title edit must expire the old reference for create_task"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before_stale_write);
    last_reference = renamed.reference_id();

    // Both MCP write paths address the same idless task and write only the caller's text.
    let appended = store
        .append_child(&last_reference, "Halfway there", date(1))
        .unwrap();
    assert!(appended.parent_id.starts_with("ephemeral:"));
    assert!(appended.id.starts_with("ephemeral:"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- LATER [#A] Ship the release\n  SCHEDULED: <2026-12-05 Sat>\n  - Draft notes\n  - Halfway there\n"
    );
    assert_no_app_properties(store.root());

    let created = store
        .create_task(
            NewTaskParent::Task(&last_reference),
            "Follow up",
            TaskMarker::Todo,
            date(1),
        )
        .unwrap();
    assert!(created.id.starts_with("ephemeral:"));
    assert_eq!(created.parent_id.as_deref(), Some(last_reference.as_str()));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        concat!(
            "- LATER [#A] Ship the release\n",
            "  SCHEDULED: <2026-12-05 Sat>\n",
            "  - Draft notes\n",
            "  - Halfway there\n",
            "  - TODO Follow up\n",
        )
    );
    assert_no_app_properties(store.root());

    let task = find(&mut store);
    store.edit(&task, Change::Complete).unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .starts_with("- DONE [#A] Ship the release\n")
    );
    assert_no_app_properties(store.root());
    for task in store.list(date(1), false).unwrap() {
        assert!(task.id().as_ref().starts_with("block:"));
        assert!(task.reference_id().starts_with("ephemeral:"));
    }
}

#[test]
fn an_external_rewrite_expires_an_idless_reference_and_never_aliases_a_neighbour() {
    let (_tmp, mut store, file) = fixture();
    let source = "- TODO First\n- TODO Second\n- TODO Third\n";
    fs::write(&file, source).unwrap();
    let before = store.list(date(1), true).unwrap();
    let first_ref = before[0].reference_id();
    assert!(first_ref.starts_with("ephemeral:"));

    // An external rewrite of one block rotates only that block's ephemeral reference.
    let rewritten = "- TODO First, rewritten\n- TODO Second\n- TODO Third\n";
    fs::write(&file, rewritten).unwrap();
    let after = store
        .reload_paths(date(1), &[PathBuf::from("pages/Studio.md")])
        .unwrap()
        .unwrap();
    assert_eq!(after.len(), 3);
    assert!(
        after.iter().all(|task| task.reference_id() != first_ref),
        "the rewritten block's reference stayed live"
    );
    // Every reference that did survive names a block with the text it was read with.
    let by_reference: HashMap<_, _> = before
        .iter()
        .map(|task| (task.reference_id(), task.block_text().to_owned()))
        .collect();
    for task in &after {
        if let Some(text) = by_reference.get(&task.reference_id()) {
            assert_eq!(task.block_text(), text, "a reference aliased another block");
        }
    }
    assert!(
        store
            .append_child(&first_ref, "late note", date(1))
            .unwrap_err()
            .downcast_ref::<StaleReference>()
            .is_some(),
        "the rewritten block's reference must answer stale"
    );
    assert!(
        store
            .create_task(
                NewTaskParent::Task(&first_ref),
                "Stale child",
                TaskMarker::Todo,
                date(1),
            )
            .err()
            .expect("create_task with a stale parent must fail")
            .downcast_ref::<StaleReference>()
            .is_some(),
        "the rewritten block's reference must answer stale for create_task"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), rewritten);

    // Inserting a block above leaves the surviving blocks' own text intact; any old reference
    // still resolves only to content it named, never to the newly inserted neighbour.
    fs::write(&file, format!("- TODO Inserted above\n{rewritten}")).unwrap();
    let inserted = store.list(date(1), true).unwrap();
    assert_eq!(inserted.len(), 4);
    let by_reference: HashMap<_, _> = after
        .iter()
        .map(|task| (task.reference_id(), task.block_text().to_owned()))
        .collect();
    for task in &inserted {
        if let Some(text) = by_reference.get(&task.reference_id()) {
            assert_eq!(
                task.block_text(),
                text,
                "an insertion aliased another block"
            );
        }
    }

    // When three identical idless blocks lose one twin, none of their old references survive:
    // ambiguity abstains instead of handing a survivor to a caller that held a deleted twin.
    fs::write(&file, "- TODO Same\n- TODO Same\n- TODO Same\n").unwrap();
    let twins = store.list(date(1), true).unwrap();
    let twin_refs: Vec<_> = twins.iter().map(Task::reference_id).collect();
    fs::write(&file, "- TODO Same\n- TODO Same\n").unwrap();
    let shrunk = store.list(date(1), true).unwrap();
    assert_eq!(shrunk.len(), 2);
    for reference in &twin_refs {
        assert!(
            shrunk.iter().all(|task| task.reference_id() != *reference),
            "a twin's expired reference was handed to a survivor: {reference}"
        );
        assert!(
            store
                .append_child(reference, "stale note", date(1))
                .unwrap_err()
                .downcast_ref::<StaleReference>()
                .is_some(),
            "{reference} must answer stale"
        );
        assert!(
            store
                .create_task(
                    NewTaskParent::Task(reference),
                    "Stale child",
                    TaskMarker::Todo,
                    date(1),
                )
                .err()
                .expect("create_task with a stale parent must fail")
                .downcast_ref::<StaleReference>()
                .is_some(),
            "{reference} must answer stale for create_task"
        );
    }
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "- TODO Same\n- TODO Same\n"
    );
    assert_no_app_properties(store.root());
}

#[test]
fn chained_reference_remaps_for_an_idless_task_point_straight_at_the_current_one() {
    let (_tmp, mut store, file) = fixture();
    fs::write(&file, "- TODO Alpha\n- TODO Beta\n").unwrap();
    let first = store.list(date(1), true).unwrap().remove(0);
    let first_ref = first.reference_id();

    store
        .edit(&first, Change::Status(TaskMarker::Doing))
        .unwrap();
    let second = store
        .list(date(1), false)
        .unwrap()
        .into_iter()
        .find(|task| task.title == "Alpha")
        .unwrap();
    let second_ref = store.refresh_reference(&first, date(1)).unwrap();
    assert_eq!(second_ref, second.reference_id());
    assert_ne!(second_ref, first_ref);

    store
        .edit(&second, Change::Status(TaskMarker::Done))
        .unwrap();
    let third_ref = store.refresh_reference(&second, date(1)).unwrap();
    assert_eq!(store.resolve_id(&first_ref), third_ref);
    assert_eq!(store.resolve_id(&second_ref), third_ref);
    assert_eq!(store.resolve_id(&third_ref), third_ref);
    assert_ne!(third_ref, second_ref);
    assert_no_app_properties(store.root());

    // Deleting Alpha and leaving Beta behind does not turn the old aliases into names for Beta.
    fs::write(&file, "- TODO Beta\n").unwrap();
    let remaining = store.list(date(1), true).unwrap();
    for reference in [&first_ref, &second_ref, &third_ref] {
        assert!(
            remaining
                .iter()
                .all(|task| task.reference_id() != *reference)
        );
        assert!(store.append_child(reference, "late", date(1)).is_err());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "- TODO Beta\n");
}

/// A created task is re-listed where the views and the calendar read it, for every parent
/// variant and with no `id::` written on the way.
#[test]
fn create_task_places_every_parent_variant_in_views_and_the_calendar() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    fs::create_dir_all(root.join("pages")).unwrap();
    fs::create_dir_all(root.join("journals")).unwrap();
    let page_file = root.join("pages/Studio.md");
    let journal_file = root.join("journals/2026_12_03.md");
    fs::write(&page_file, "- todos\n  - TODO Seeded\n").unwrap();
    fs::write(&journal_file, "- todos\n  - TODO Journal seeded\n").unwrap();
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    assert_no_app_properties(store.root());
    let today = date(3);
    let horizon = Horizon::default();

    let page_root = store
        .create_task(
            NewTaskParent::Page("Studio"),
            "Page root",
            TaskMarker::Todo,
            today,
        )
        .unwrap();
    assert_eq!(page_root.page, "Studio");
    assert_eq!(page_root.section, None);
    assert!(page_root.id.starts_with("ephemeral:"));
    let tasks = store.list(today, true).unwrap();
    let page_task = tasks.iter().find(|task| task.title == "Page root").unwrap();
    assert_eq!(page_task.page(), "Studio");
    assert_eq!(page_task.journal_date(), None);
    assert!(!View::Today.includes(page_task, today, horizon));
    assert_eq!(page_task.calendar_dates().collect::<Vec<_>>(), []);

    let page_section = store
        .create_task(
            NewTaskParent::Section {
                page: "Studio",
                section: "todos",
            },
            "Page section",
            TaskMarker::Todo,
            today,
        )
        .unwrap();
    assert_eq!(page_section.page, "Studio");
    assert_eq!(page_section.section.as_deref(), Some("todos"));
    assert!(page_section.id.starts_with("ephemeral:"));
    let page_text = fs::read_to_string(&page_file).unwrap();
    let section_line = page_text
        .lines()
        .find(|line| line.contains("TODO Page section"))
        .unwrap();
    assert!(section_line.starts_with("  -"), "{page_text}");
    let tasks = store.list(today, true).unwrap();
    let page_section_task = tasks
        .iter()
        .find(|task| task.title == "Page section")
        .unwrap();
    assert_eq!(page_section_task.page(), "Studio");
    assert_eq!(page_section_task.journal_date(), None);
    assert!(!View::Today.includes(page_section_task, today, horizon));
    assert_eq!(page_section_task.calendar_dates().collect::<Vec<_>>(), []);

    let journal_root = store
        .create_task(
            NewTaskParent::Journal(today),
            "Journal root",
            TaskMarker::Todo,
            today,
        )
        .unwrap();
    assert_eq!(journal_root.section, None);
    assert!(journal_root.id.starts_with("ephemeral:"));
    let tasks = store.list(today, true).unwrap();
    let journal_task = tasks
        .iter()
        .find(|task| task.title == "Journal root")
        .unwrap();
    assert_eq!(journal_task.journal_date(), Some(today));
    assert_eq!(journal_task.page(), journal_root.page);
    assert!(View::Today.includes(journal_task, today, horizon));
    assert_eq!(
        journal_task.calendar_dates().collect::<Vec<_>>(),
        [(today, DateKind::Written)]
    );
    let journal_index = tasks
        .iter()
        .position(|task| task.title == "Journal root")
        .unwrap();
    let buckets = calendar_buckets(tasks.iter().enumerate());
    assert!(
        buckets[&today].contains(&(journal_index, DateKind::Written)),
        "{buckets:?}"
    );

    let journal_section = store
        .create_task(
            NewTaskParent::JournalSection {
                date: today,
                section: "todos",
            },
            "Journal section",
            TaskMarker::Todo,
            today,
        )
        .unwrap();
    assert_eq!(journal_section.section.as_deref(), Some("todos"));
    assert!(journal_section.id.starts_with("ephemeral:"));
    let journal_text = fs::read_to_string(&journal_file).unwrap();
    let journal_section_line = journal_text
        .lines()
        .find(|line| line.contains("TODO Journal section"))
        .unwrap();
    assert!(journal_section_line.starts_with("  -"), "{journal_text}");
    let tasks = store.list(today, true).unwrap();
    let journal_section_task = tasks
        .iter()
        .find(|task| task.title == "Journal section")
        .unwrap();
    assert_eq!(journal_section_task.journal_date(), Some(today));
    assert_eq!(journal_section_task.page(), journal_section.page);
    assert!(View::Today.includes(journal_section_task, today, horizon));
    assert_eq!(
        journal_section_task.calendar_dates().collect::<Vec<_>>(),
        [(today, DateKind::Written)]
    );
    let journal_section_index = tasks
        .iter()
        .position(|task| task.title == "Journal section")
        .unwrap();
    let buckets = calendar_buckets(tasks.iter().enumerate());
    assert!(
        buckets[&today].contains(&(journal_section_index, DateKind::Written)),
        "{buckets:?}"
    );
    assert_no_app_properties(store.root());
}
