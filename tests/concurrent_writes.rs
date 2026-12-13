//! Concurrent write stress tests for the graph write path.
//!
//! These tests simulate Logseq (or cloud sync / another `TaskStore` process) modifying Markdown
//! files while `TaskStore` reads and writes the same graph.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use chrono::NaiveDate;
use jiff::ZonedDateTime;
use logseq_graph::{
    document::EditError,
    domain::{PlanningKind, Priority, TaskMarker},
    engine::{WriteError, WriteState},
    source::{LockError, SourceError},
};
use logseq_todo::tasks::{
    Cadence, Change, NewTaskParent, PartialCreate, Repeat, RepeatUnit, StaleReference,
    TaskEditError, TaskStore, write_error, write_state,
};

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn atomic_write(path: &Path, content: &str, seq: usize) {
    if !try_atomic_write(path, content, seq) {
        let _ = fs::write(path, content);
    }
}

/// Write `content` to `path` via a sibling temp file + rename, mimicking Electron/Logseq saves.
fn try_atomic_write(path: &Path, content: &str, seq: usize) -> bool {
    let tmp = path.with_file_name(format!(".logseq-external-{seq}.tmp"));
    if fs::write(&tmp, content).is_ok() && fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = fs::remove_file(&tmp);
    false
}

/// Whether an error returned during concurrent external writes is an expected concurrency refusal
/// rather than corruption or an unhandled failure.
fn is_expected_concurrency_error(error: &anyhow::Error) -> bool {
    if error.downcast_ref::<TaskEditError>().is_some()
        || error.downcast_ref::<StaleReference>().is_some()
        || error.downcast_ref::<PartialCreate>().is_some()
        || error
            .chain()
            .any(|cause| cause.downcast_ref::<StaleReference>().is_some())
        || error
            .chain()
            .any(|cause| cause.downcast_ref::<PartialCreate>().is_some())
    {
        return true;
    }
    if error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<SourceError>(),
            Some(
                SourceError::ChangedDuringWrite { .. }
                    | SourceError::ReplacementConflict { .. }
                    | SourceError::ReplacementInterrupted { .. }
                    | SourceError::NotUtf8 { .. }
                    | SourceError::Io { .. }
            )
        )
    }) {
        return true;
    }
    matches!(
        write_error(error),
        Some(
            WriteError::StaleVersion { .. }
                | WriteError::PageNotFound { .. }
                | WriteError::PageExists { .. }
                | WriteError::BlockNotFound { .. }
                | WriteError::EphemeralNotFound { .. }
                | WriteError::Lock(LockError::Busy { .. })
                | WriteError::Edit(EditError::BlockNotFound | EditError::PathOutOfRange)
        )
    )
}

fn check_leftover_temp_files(dir: &Path, reported: &[ReportedRecovery]) -> anyhow::Result<()> {
    let dir = fs::canonicalize(dir)?;
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".logseq-graph-tmp-")
            || name.starts_with(".logseq-external-")
            || name.ends_with(".recovery")
        {
            anyhow::ensure!(
                reported
                    .iter()
                    .any(|report| report.recovery == entry.path()),
                "unreported temporary/recovery file: {}",
                entry.path().display()
            );
        }
    }
    Ok(())
}

struct ReportedRecovery {
    page: PathBuf,
    recovery: PathBuf,
    before: Option<String>,
}

impl ReportedRecovery {
    fn from_error(error: &anyhow::Error, page: &Path, before: Option<String>) -> Option<Self> {
        let (path, recovery) =
            error
                .chain()
                .find_map(|cause| match cause.downcast_ref::<SourceError>()? {
                    SourceError::ReplacementConflict { path, recovery, .. }
                    | SourceError::ReplacementInterrupted { path, recovery, .. } => {
                        Some((path, recovery))
                    }
                    _ => None,
                })?;
        assert_eq!(path, page, "replacement error named the wrong page");
        assert_eq!(recovery.parent(), path.parent());
        assert_ne!(recovery, path);
        assert_eq!(
            recovery.extension().and_then(|ext| ext.to_str()),
            Some("recovery")
        );
        Some(Self {
            page: path.clone(),
            recovery: recovery.clone(),
            before,
        })
    }
}

fn check_preserved_markdown(
    reported: &[ReportedRecovery],
    saves: &HashMap<PathBuf, Vec<String>>,
) -> anyhow::Result<()> {
    let mut recovered = HashMap::<&Path, Vec<String>>::new();
    for report in reported {
        let content = fs::read_to_string(&report.recovery)?;
        anyhow::ensure!(
            report.before.as_ref() == Some(&content)
                || saves
                    .get(&report.page)
                    .is_some_and(|versions| versions.contains(&content)),
            "recovery {} does not contain an intact version of {}",
            report.recovery.display(),
            report.page.display()
        );
        recovered.entry(&report.page).or_default().push(content);
    }
    for (page, versions) in saves {
        // The simulator supersedes older saves; Todo can change task titles but not these notes.
        let latest = versions.last().unwrap();
        let live = fs::read_to_string(page)?;
        for note in latest
            .lines()
            .filter(|line| line.starts_with("- Logseq ") || line.starts_with("- Journal entry "))
        {
            anyhow::ensure!(
                live.lines().any(|line| line == note)
                    || recovered.get(page.as_path()).is_some_and(|copies| {
                        copies
                            .iter()
                            .any(|copy| copy.lines().any(|line| line == note))
                    }),
                "external note ({note}) missing from {} and its recovery copies",
                page.display()
            );
        }
    }
    Ok(())
}

fn assert_graph_healthy(root: &Path, today: NaiveDate) -> Vec<logseq_todo::tasks::Task> {
    assert_graph_healthy_after_recovery(root, today, &[])
}

fn assert_graph_healthy_after_recovery(
    root: &Path,
    today: NaiveDate,
    reported: &[ReportedRecovery],
) -> Vec<logseq_todo::tasks::Task> {
    for subdir in ["pages", "journals"] {
        let dir = root.join(subdir);
        if !dir.exists() {
            continue;
        }
        check_leftover_temp_files(&dir, reported).unwrap();
        let entries = fs::read_dir(&dir).unwrap();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
                fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("{} is not valid UTF-8: {err}", path.display()));
            }
        }
    }
    let verify_tmp = tempfile::tempdir().unwrap();
    let mut fresh = TaskStore::open_at(root, &verify_tmp.path().join("verify.sqlite")).unwrap();
    let tasks = fresh.list(today, true).unwrap();
    let skipped: Vec<_> = fresh.skipped_pages().map(Path::to_owned).collect();
    assert!(
        skipped.is_empty(),
        "expected no skipped/corrupted pages after stress run, found: {skipped:?}"
    );
    tasks
}

#[test]
fn logseq_concurrent_edits_preserve_all_markdown_without_corruption() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("graph");
    let pages = root.join("pages");
    let journals = root.join("journals");
    fs::create_dir_all(&pages).unwrap();
    fs::create_dir_all(&journals).unwrap();

    let work_file = pages.join("Work.md");
    let personal_file = pages.join("Personal.md");
    let journal_file = journals.join("2026_12_12.md");

    let work_base = concat!(
        "- DOING Ship release\n",
        "  id:: 61111111-1111-4111-8111-111111111111\n",
        "  - Checklist\n",
        "    - Verify macOS zip\n",
        "- TODO Review PR\n",
        "  id:: 62222222-2222-4222-8222-222222222222\n",
    );
    let personal_base = concat!(
        "- TODO Buy groceries\n",
        "  - Milk\n",
        "- DOING Read book\n",
    );
    let journal_base = "- TODO Morning standup\n";

    fs::write(&work_file, work_base).unwrap();
    fs::write(&personal_file, personal_base).unwrap();
    fs::write(&journal_file, journal_base).unwrap();

    let today = date(12);
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    store.list(today, false).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let external_writes = Arc::new(AtomicUsize::new(0));
    let stop_bg = Arc::clone(&stop);
    let writes_bg = Arc::clone(&external_writes);
    let bg_work = work_file.clone();
    let bg_personal = personal_file.clone();
    let bg_journal = journal_file.clone();

    let logseq_thread = thread::spawn(move || {
        let mut seq = 0usize;
        let mut saves = HashMap::<PathBuf, Vec<String>>::new();
        while !stop_bg.load(Ordering::Relaxed) {
            let save = match seq % 4 {
                0 => {
                    // Simulate Logseq appending a note to Work.md via atomic save.
                    fs::read_to_string(&bg_work).ok().map(|current| {
                        let base = if current.lines().count() > 40 {
                            work_base
                        } else {
                            &current
                        };
                        (&bg_work, format!("{base}- Logseq note {seq}\n"))
                    })
                }
                1 => {
                    // Simulate Logseq prepending a block above idless tasks, shifting preorders.
                    let next = format!("- Logseq banner {seq}\n{personal_base}");
                    Some((&bg_personal, next))
                }
                2 => {
                    // Direct in-place write to journal page.
                    let next = format!("{journal_base}- Journal entry {seq}\n");
                    Some((&bg_journal, next))
                }
                _ => {
                    // Toggle an external marker in Work.md while keeping durable IDs intact.
                    let marker = if seq % 8 == 3 { "DOING" } else { "TODO" };
                    let next = format!(
                        "- {marker} Ship release\n  id:: 61111111-1111-4111-8111-111111111111\n  - Checklist\n    - Verify macOS zip\n- TODO Review PR\n  id:: 62222222-2222-4222-8222-222222222222\n- Logseq edit {seq}\n"
                    );
                    Some((&bg_work, next))
                }
            };
            if let Some((path, next)) = save {
                let start = std::time::SystemTime::now();
                let saved = if path == &bg_journal {
                    fs::write(path, &next).is_ok()
                } else {
                    try_atomic_write(path, &next, seq)
                };
                if path == &bg_personal {
                    eprintln!(
                        "TRACE external seq={seq} start={start:?} end={:?} saved={saved} bytes={next:?}",
                        std::time::SystemTime::now()
                    );
                }
                if saved {
                    saves.entry(path.clone()).or_default().push(next);
                    writes_bg.fetch_add(1, Ordering::Relaxed);
                }
            }
            seq += 1;
            let pause = if seq.is_multiple_of(4) { 60 } else { 15 };
            thread::sleep(Duration::from_millis(pause));
        }
        saves
    });

    // Wait briefly so the external writer is actively running before we start our write burst.
    while external_writes.load(Ordering::Relaxed) < 2 {
        thread::sleep(Duration::from_millis(1));
    }

    let mut store_ok = 0usize;
    let mut store_err = 0usize;
    let mut reported = Vec::new();

    for step in 0..60 {
        let tasks = match store.list(today, true) {
            Ok(tasks) => tasks,
            Err(err) => {
                assert!(
                    is_expected_concurrency_error(&err),
                    "unexpected list error at step {step}: {err:#}"
                );
                store_err += 1;
                continue;
            }
        };
        let Some(work_task) = tasks.iter().find(|t| t.page() == "Work") else {
            continue;
        };

        let target = if step % 8 == 5 {
            &personal_file
        } else {
            &work_file
        };
        let before = fs::read_to_string(target).ok();
        let result: anyhow::Result<()> = match step % 8 {
            0 => store.edit(work_task, Change::Complete).map(|_| ()),
            1 => store
                .edit(work_task, Change::Priority(Some(Priority::A)))
                .map(|_| ()),
            2 => store
                .edit(
                    work_task,
                    Change::Planning(PlanningKind::Scheduled, Some(date(15))),
                )
                .map(|_| ()),
            3 => store
                .edit(work_task, Change::Title(format!("Ship release v{step}")))
                .map(|_| ()),
            4 => store
                .edit(
                    work_task,
                    Change::FoldBlock(work_task.fold().clone(), step % 16 == 4),
                )
                .map(|_| ()),
            5 => {
                if let Some(personal_task) = tasks.iter().find(|t| t.page() == "Personal") {
                    eprintln!(
                        "TRACE source link step={step} title={:?} before={before:?}",
                        personal_task.title
                    );
                    let result = store.source_link(personal_task).map(|_| ());
                    eprintln!(
                        "TRACE source link step={step} result={result:?} live={:?}",
                        fs::read_to_string(&personal_file)
                    );
                    result
                } else {
                    Ok(())
                }
            }
            6 => store
                .create_task(
                    NewTaskParent::Page("Work"),
                    &format!("Created task {step}"),
                    TaskMarker::Todo,
                    today,
                )
                .map(|_| ()),
            _ => store
                .append_child(
                    &work_task.reference_id(),
                    &format!("Progress step {step}"),
                    today,
                )
                .map(|_| ()),
        };

        match result {
            Ok(()) => store_ok += 1,
            Err(err) => {
                // An external save can replace the inserted child before Graph reads its answer.
                let lost_insert_answer = step % 8 == 7
                    && matches!(
                        write_error(&err),
                        Some(WriteError::IndexAfterWrite {
                            page,
                            cause: logseq_graph::index::IndexError::CorruptRow {
                                column: "blocks.preorder",
                                ..
                            },
                            ..
                        }) if page == "Work"
                    );
                if !is_expected_concurrency_error(&err) && !lost_insert_answer {
                    stop.store(true, Ordering::Relaxed);
                    logseq_thread.join().unwrap();
                    eprintln!(
                        "TRACE final Personal.md={:?}",
                        fs::read_to_string(&personal_file)
                    );
                    panic!("unexpected write error at step {step}: {err:#}");
                }
                reported.extend(ReportedRecovery::from_error(&err, target, before));
                store_err += 1;
            }
        }

        if step % 5 == 0 {
            let _ = store.reload_paths(
                today,
                &[
                    PathBuf::from("pages/Work.md"),
                    PathBuf::from("pages/Personal.md"),
                    PathBuf::from("journals/2026_12_12.md"),
                ],
            );
        }
    }

    stop.store(true, Ordering::Relaxed);
    let saves = logseq_thread.join().unwrap();

    assert!(
        external_writes.load(Ordering::Relaxed) > 0 && !saves.is_empty(),
        "external Logseq simulator must have performed writes"
    );
    assert!(
        store_ok > 0,
        "at least some TaskStore writes should succeed (ok={store_ok}, err={store_err})"
    );

    check_preserved_markdown(&reported, &saves).unwrap();
    let fresh_tasks = assert_graph_healthy_after_recovery(&root, today, &reported);
    let store_tasks = store.list(today, true).unwrap();
    assert_eq!(store_tasks.len(), fresh_tasks.len());
}

#[test]
fn source_link_trace_replay() {
    if std::env::var_os("TRACE_REPLAY_PERSONAL").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();
    let personal = pages.join("Personal.md");
    fs::write(
        &personal,
        "- TODO Buy groceries\n  - Milk\n- DOING Read book\n",
    )
    .unwrap();
    let mut store = TaskStore::open_at(&root, &temp.path().join("index.sqlite")).unwrap();
    let tasks = store.list(date(12), true).unwrap();
    let groceries = tasks
        .iter()
        .find(|task| task.title == "Buy groceries")
        .unwrap();
    let result = store.source_link(groceries).map(|(link, _)| link);
    let final_text = fs::read_to_string(personal).unwrap();
    eprintln!("TRACE replay source_link={result:?} final={final_text:?}");
    assert_eq!(final_text, std::env::var("TRACE_REPLAY_PERSONAL").unwrap());
    let error = result.expect_err("do not return a source link after an external overwrite");
    assert!(
        matches!(write_error(&error), Some(WriteError::OverwrittenAfterWrite { page, .. }) if page == "Personal"),
        "{error:?}"
    );
    assert_eq!(write_state(&error), WriteState::FileChanged);
    eprintln!("TRACE replay confirmed OverwrittenAfterWrite (file_changed)");
}

#[test]
fn recovery_requires_a_report_and_preserves_the_displaced_markdown() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(tmp.path()).unwrap();
    let page = dir.join("Work.md");
    let recovery = dir.join(".logseq-graph-tmp-test.saved.recovery");
    let displaced = "- TODO External task\n- Logseq note 4\n";
    let saves = HashMap::from([(page.clone(), vec![displaced.to_owned()])]);

    fs::write(&page, "- TODO Todo's replacement\n").unwrap();
    fs::write(&recovery, displaced).unwrap();

    assert!(check_leftover_temp_files(&dir, &[]).is_err());
    let error = anyhow::Error::new(WriteError::Source(SourceError::ReplacementConflict {
        path: page.clone(),
        recovery: recovery.clone(),
        sync_error: None,
    }));
    let report = ReportedRecovery::from_error(&error, &page, None).unwrap();
    let reported = [report];
    check_leftover_temp_files(&dir, &reported).unwrap();
    check_preserved_markdown(&reported, &saves).unwrap();

    fs::write(&recovery, "- Logseq note 4\n").unwrap();
    assert!(check_preserved_markdown(&reported, &saves).is_err());

    let earlier = "- TODO External task\n- Logseq note 0\n";
    let saves = HashMap::from([(page, vec![earlier.to_owned(), displaced.to_owned()])]);
    fs::write(&recovery, earlier).unwrap();
    assert!(check_preserved_markdown(&reported, &saves).is_err());
}

#[test]
fn external_rewrite_before_each_write_kind_never_clobbers_logseq() {
    let today = date(12);

    // 1. Stale Title edit and stale StatusUndo must be refused and leave Logseq's bytes intact.
    {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Tasks.md");
        fs::write(
            &file,
            "- DOING Alpha\n  id:: 61111111-1111-4111-8111-111111111111\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let task = store.list(today, false).unwrap().remove(0);
        let undo = store
            .edit(&task, Change::Status(TaskMarker::Todo))
            .unwrap()
            .unwrap();
        let task_after = store.list(today, false).unwrap().remove(0);

        let logseq_version =
            "- TODO Alpha edited in Logseq\n  id:: 61111111-1111-4111-8111-111111111111\n";
        fs::write(&file, logseq_version).unwrap();

        let title_err = store
            .edit(&task_after, Change::Title("Stale rename".into()))
            .unwrap_err();
        assert_eq!(write_state(&title_err), WriteState::Unwritten);
        assert_eq!(fs::read_to_string(&file).unwrap(), logseq_version);

        let undo_err = store
            .edit(&task_after, Change::Undo(Box::new(undo)))
            .unwrap_err();
        assert_eq!(write_state(&undo_err), WriteState::Unwritten);
        assert_eq!(fs::read_to_string(&file).unwrap(), logseq_version);
    }

    // 2. Stale FoldBlock on an ephemeral outline entry must never fold a shifted neighbour.
    {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Fold.md");
        fs::write(&file, "- DOING Parent\n  - Notes\n    - Leaf\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let parent = store.list(today, false).unwrap().remove(0);
        let note_fold = parent.outline()[0].fold().clone();

        let logseq_version = "- Inserted by Logseq\n- DOING Parent\n  - Notes\n    - Leaf\n";
        fs::write(&file, logseq_version).unwrap();

        let err = store
            .edit(&parent, Change::FoldBlock(note_fold, true))
            .unwrap_err();
        assert_eq!(write_state(&err), WriteState::Unwritten);
        assert_eq!(fs::read_to_string(&file).unwrap(), logseq_version);
    }

    // 3. source_link on an idless task whose page changed must fall back to page URL without writing.
    {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Link.md");
        fs::write(&file, "- TODO Original\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let task = store.list(today, false).unwrap().remove(0);

        let logseq_version = "- TODO Changed by Logseq\n";
        fs::write(&file, logseq_version).unwrap();

        let (url, assignment) = store.source_link(&task).unwrap();
        assert!(url.contains("?page=Link"), "expected page fallback: {url}");
        assert!(assignment.is_none());
        assert_eq!(fs::read_to_string(&file).unwrap(), logseq_version);
    }

    // 4. Durable-id task edits when Logseq edits a sibling block on the same page must never
    //    clobber Logseq's sibling edit (whether the edit merges cleanly or refuses as stale).
    let changes: Vec<(&str, Change)> = vec![
        ("complete", Change::Complete),
        ("status", Change::Status(TaskMarker::Doing)),
        ("priority", Change::Priority(Some(Priority::B))),
        (
            "planning",
            Change::Planning(PlanningKind::Deadline, Some(date(20))),
        ),
        (
            "repeat",
            Change::Repeat(
                PlanningKind::Scheduled,
                Some(Repeat::new(Cadence::Once, 2, RepeatUnit::Day)),
            ),
        ),
    ];
    for (label, change) in changes {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Sibling.md");
        fs::write(
            &file,
            concat!(
                "- TODO Target\n",
                "  id:: 61111111-1111-4111-8111-111111111111\n",
                "  SCHEDULED: <2026-12-12 Sat>\n",
                "- Sibling before\n",
            ),
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let target = store.list(today, false).unwrap().remove(0);

        let sibling_marker = format!("Sibling edited by Logseq during {label}");
        fs::write(
            &file,
            format!(
                "- TODO Target\n  id:: 61111111-1111-4111-8111-111111111111\n  SCHEDULED: <2026-12-12 Sat>\n- {sibling_marker}\n"
            ),
        )
        .unwrap();

        if let Err(err) = store.edit(&target, change) {
            assert!(
                is_expected_concurrency_error(&err),
                "unexpected error for {label}: {err:#}"
            );
        }
        let on_disk = fs::read_to_string(&file).unwrap();
        assert!(
            on_disk.contains(&sibling_marker),
            "{label} clobbered Logseq's sibling edit:\n{on_disk}"
        );
    }

    // 5. append_child against an ephemeral task deleted externally must fail with StaleReference.
    {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Notes.md");
        fs::write(&file, "- TODO Ephemeral\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let reference = store.list(today, false).unwrap()[0].reference_id();

        let logseq_version = "- Plain note after deletion\n";
        fs::write(&file, logseq_version).unwrap();
        store.list(today, true).unwrap();

        let err = store
            .append_child(&reference, "Should not land", today)
            .unwrap_err();
        assert!(
            err.downcast_ref::<StaleReference>().is_some(),
            "expected StaleReference, got: {err:#}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), logseq_version);
    }
}

fn run_multi_store_stress(shared_index: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();
    fs::write(
        pages.join("Shared.md"),
        concat!(
            "- TODO Shared anchor\n",
            "  id:: 61111111-1111-4111-8111-111111111111\n",
            "- TODO Shared second\n",
            "  id:: 62222222-2222-4222-8222-222222222222\n",
        ),
    )
    .unwrap();

    const WORKERS: usize = 4;
    const ITERS: usize = 12;
    let today = date(12);
    let barrier = Arc::new(Barrier::new(WORKERS));
    let shared_index_path = tmp.path().join("shared-index.sqlite");

    // Pre-initialize the index once so workers contend on steady-state reads/writes.
    {
        let mut init = TaskStore::open_at(&root, &shared_index_path).unwrap();
        init.list(today, false).unwrap();
    }

    let handles: Vec<_> = (0..WORKERS)
        .map(|worker| {
            let root = root.clone();
            let index = if shared_index {
                shared_index_path.clone()
            } else {
                tmp.path().join(format!("worker-{worker}.sqlite"))
            };
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                let mut store = TaskStore::open_at(&root, &index).unwrap();
                let mut created_tokens = Vec::new();
                let mut note_tokens = Vec::new();
                barrier.wait();

                for iter in 0..ITERS {
                    // Create a task on the shared page.
                    let shared_token = format!("w{worker}-shared-{iter}");
                    match store.create_task(
                        NewTaskParent::Page("Shared"),
                        &shared_token,
                        TaskMarker::Todo,
                        today,
                    ) {
                        Ok(_) => created_tokens.push(("Shared.md".to_owned(), shared_token)),
                        Err(err) => assert!(
                            is_expected_concurrency_error(&err),
                            "worker {worker} iter {iter} create_task(Shared): {err:#}"
                        ),
                    }

                    // Create a task on a worker-private page (should always succeed or only hit lock busy).
                    let own_page = format!("Worker{worker}");
                    let own_token = format!("w{worker}-own-{iter}");
                    match store.create_task(
                        NewTaskParent::Page(&own_page),
                        &own_token,
                        TaskMarker::Todo,
                        today,
                    ) {
                        Ok(_) => created_tokens.push((format!("{own_page}.md"), own_token)),
                        Err(err) => assert!(
                            is_expected_concurrency_error(&err),
                            "worker {worker} iter {iter} create_task({own_page}): {err:#}"
                        ),
                    }

                    // Append a progress note under the durable shared anchor.
                    let note = format!("note-w{worker}-{iter}");
                    match store.append_child(
                        "id:61111111-1111-4111-8111-111111111111",
                        &note,
                        today,
                    ) {
                        Ok(_) => note_tokens.push(note),
                        Err(err) => assert!(
                            is_expected_concurrency_error(&err),
                            "worker {worker} iter {iter} append_child: {err:#}"
                        ),
                    }

                    // Edit priority/status on the second durable shared task.
                    if let Ok(tasks) = store.list(today, true)
                        && let Some(target) = tasks
                            .iter()
                            .find(|t| t.reference_id() == "id:62222222-2222-4222-8222-222222222222")
                    {
                        let change = if (worker + iter) % 2 == 0 {
                            Change::Priority(Some(Priority::A))
                        } else {
                            Change::Status(TaskMarker::Doing)
                        };
                        if let Err(err) = store.edit(target, change) {
                            assert!(
                                is_expected_concurrency_error(&err),
                                "worker {worker} iter {iter} edit: {err:#}"
                            );
                        }
                    }
                }
                (created_tokens, note_tokens)
            })
        })
        .collect();

    let mut all_created = Vec::new();
    let mut all_notes = Vec::new();
    for handle in handles {
        let (created, notes) = handle.join().unwrap();
        all_created.extend(created);
        all_notes.extend(notes);
    }

    assert!(
        !all_created.is_empty(),
        "expected concurrent create_task calls to succeed (shared_index={shared_index})"
    );
    assert!(
        !all_notes.is_empty(),
        "expected concurrent append_child calls to succeed (shared_index={shared_index})"
    );

    // Every acknowledged write must be present on disk (zero lost writes).
    for (file_name, token) in &all_created {
        let content = fs::read_to_string(pages.join(file_name)).unwrap();
        assert!(
            content.contains(token),
            "lost acknowledged create_task {token:?} in {file_name} (shared_index={shared_index})"
        );
    }
    let shared_content = fs::read_to_string(pages.join("Shared.md")).unwrap();
    for note in &all_notes {
        assert!(
            shared_content.contains(note),
            "lost acknowledged append_child {note:?} in Shared.md (shared_index={shared_index})"
        );
    }

    let fresh_tasks = assert_graph_healthy(&root, today);
    let mut verifier = TaskStore::open_at(&root, &shared_index_path).unwrap();
    let indexed_tasks = verifier.list(today, true).unwrap();
    assert_eq!(indexed_tasks.len(), fresh_tasks.len());
}

#[test]
fn multiple_stores_concurrent_writes_on_shared_graph_and_shared_index() {
    run_multi_store_stress(true);
}

#[test]
fn multiple_stores_concurrent_writes_on_shared_graph_and_separate_indexes() {
    run_multi_store_stress(false);
}

#[test]
fn external_delete_rename_and_unreadable_bytes_during_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();

    let healthy = pages.join("Healthy.md");
    let volatile = pages.join("Volatile.md");
    let renamed = pages.join("VolatileRenamed.md");

    fs::write(
        &healthy,
        "- TODO Healthy task\n  id:: 61111111-1111-4111-8111-111111111111\n",
    )
    .unwrap();
    fs::write(
        &volatile,
        "- TODO Volatile task\n  id:: 62222222-2222-4222-8222-222222222222\n",
    )
    .unwrap();

    let today = date(12);
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    store.list(today, false).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let bg_volatile = volatile.clone();
    let bg_renamed = renamed.clone();

    let chaos_thread = thread::spawn(move || {
        let mut cycle = 0usize;
        while !stop_bg.load(Ordering::Relaxed) {
            match cycle % 4 {
                0 => {
                    // Brief invalid UTF-8 (e.g. partial sync write).
                    let _ = fs::write(&bg_volatile, [0xff, 0xfe, 0x00]);
                }
                1 => {
                    // Restore valid Markdown.
                    let _ = fs::remove_file(&bg_renamed);
                    atomic_write(
                        &bg_volatile,
                        &format!(
                            "- TODO Volatile task {cycle}\n  id:: 62222222-2222-4222-8222-222222222222\n"
                        ),
                        cycle,
                    );
                }
                2 => {
                    // Rename away.
                    let _ = fs::rename(&bg_volatile, &bg_renamed);
                }
                _ => {
                    // Delete both.
                    let _ = fs::remove_file(&bg_volatile);
                    let _ = fs::remove_file(&bg_renamed);
                }
            }
            cycle += 1;
            thread::sleep(Duration::from_millis(3));
        }
        // Leave the graph in a clean, valid state at the end.
        let _ = fs::remove_file(&bg_renamed);
        atomic_write(
            &bg_volatile,
            "- TODO Volatile recovered\n  id:: 62222222-2222-4222-8222-222222222222\n",
            9999,
        );
    });

    let mut healthy_edits = 0usize;
    for step in 0..40 {
        let _ = store.reload_paths(
            today,
            &[
                PathBuf::from("pages/Volatile.md"),
                PathBuf::from("pages/VolatileRenamed.md"),
            ],
        );
        let tasks = match store.list(today, true) {
            Ok(tasks) => tasks,
            Err(err) => {
                assert!(
                    is_expected_concurrency_error(&err),
                    "unexpected list error at step {step}: {err:#}"
                );
                continue;
            }
        };

        // Healthy page must always remain writable even while Volatile.md is broken/missing.
        let healthy_task = tasks
            .iter()
            .find(|t| t.page() == "Healthy")
            .expect("Healthy task must never disappear");
        let next_priority = if step % 2 == 0 {
            Some(Priority::A)
        } else {
            Some(Priority::B)
        };
        store
            .edit(healthy_task, Change::Priority(next_priority))
            .expect("Healthy page edit must not be blocked by Volatile.md");
        healthy_edits += 1;

        // Volatile page edits may succeed or fail cleanly, never panic.
        if let Some(volatile_task) = tasks.iter().find(|t| t.page() == "Volatile")
            && let Err(err) = store.edit(volatile_task, Change::Complete)
        {
            assert!(
                is_expected_concurrency_error(&err)
                    || matches!(
                        write_error(&err),
                        Some(WriteError::ReReadAfterWrite { page, path })
                            if page == "Volatile" && path.ends_with("pages/Volatile.md")
                    ),
                "unexpected volatile write error at step {step}: {err:#}"
            );
        }
    }

    stop.store(true, Ordering::Relaxed);
    chaos_thread.join().unwrap();

    assert!(
        healthy_edits > 0,
        "Healthy page edits must succeed even while Volatile.md is broken/missing"
    );
    let final_tasks = assert_graph_healthy(&root, today);
    let store_tasks = store.list(today, true).unwrap();
    assert_eq!(store_tasks.len(), final_tasks.len());
    assert!(store_tasks.iter().any(|t| t.title == "Healthy task"));
    assert!(store_tasks.iter().any(|t| t.title == "Volatile recovered"));
    assert_eq!(store.skipped_pages().count(), 0);
}

#[test]
fn concurrent_card_reviews_respect_external_page_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    fs::create_dir_all(&pages).unwrap();
    let deck_file = pages.join("Deck.md");

    let initial = concat!(
        "- Deck\n",
        "  - Prompt one #card\n",
        "    - Answer one\n",
        "  - Prompt two #card\n",
        "    - Answer two\n",
    );
    fs::write(&deck_file, initial).unwrap();

    let now: ZonedDateTime = "2026-12-12T12:00:00Z[UTC]".parse().unwrap();
    let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();

    // Deterministic check: an external edit invalidates a previously loaded Card version.
    let deck = store.cards(&now).unwrap();
    assert_eq!(deck.cards.len(), 2);
    let external = format!("{initial}- External note added by Logseq\n");
    fs::write(&deck_file, &external).unwrap();
    let err = store.review_card(&deck.cards[0], 3, &now).unwrap_err();
    assert!(
        is_expected_concurrency_error(&err),
        "expected concurrency error for stale card review, got: {err:#}"
    );
    assert_eq!(fs::read_to_string(&deck_file).unwrap(), external);

    // Concurrent check: external thread appends notes while TaskStore reviews cards.
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let bg_deck = deck_file.clone();
    let external_thread = thread::spawn(move || {
        let mut seq = 0usize;
        while !stop_bg.load(Ordering::Relaxed) {
            let current = fs::read_to_string(&bg_deck).unwrap_or_default();
            if current.contains("#card") {
                let next = format!("{current}- External card note {seq}\n");
                atomic_write(&bg_deck, &next, seq);
            }
            seq += 1;
            thread::sleep(Duration::from_millis(3));
        }
    });

    for step in 0..20 {
        let deck = match store.cards(&now) {
            Ok(deck) => deck,
            Err(err) => {
                assert!(
                    is_expected_concurrency_error(&err),
                    "unexpected cards() error at step {step}: {err:#}"
                );
                continue;
            }
        };
        if let Some(card) = deck.cards.get(step % deck.cards.len().max(1))
            && let Err(err) = store.review_card(card, 3, &now)
        {
            assert!(
                is_expected_concurrency_error(&err),
                "unexpected review_card() error at step {step}: {err:#}"
            );
        }
    }

    stop.store(true, Ordering::Relaxed);
    external_thread.join().unwrap();

    assert_graph_healthy(&root, date(12));
    store.list(date(12), true).unwrap();
    let final_deck = store.cards(&now).unwrap();
    assert_eq!(final_deck.cards.len(), 2);
}
