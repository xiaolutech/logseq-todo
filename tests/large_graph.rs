use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use chrono::NaiveDate;
use jiff::ZonedDateTime;
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{
    presentation::{
        Group, calendar_buckets, calendar_shows, completed_in_view, nest_task_groups, row_previews,
        task_group, task_hierarchy, task_lookup,
    },
    tasks::{Change, Horizon, NewTaskParent, Task, TaskSearch, TaskStore, View, status_group},
};

const ALL_VIEWS: [View; 15] = [
    View::Today,
    View::Overdue,
    View::Upcoming,
    View::Anytime,
    View::Someday,
    View::Completed,
    View::Calendar,
    View::Status(TaskMarker::Todo),
    View::Status(TaskMarker::Doing),
    View::Status(TaskMarker::Waiting),
    View::Status(TaskMarker::Later),
    View::Status(TaskMarker::Now),
    View::Status(TaskMarker::InProgress),
    View::Status(TaskMarker::Done),
    View::Status(TaskMarker::Canceled),
];

struct Budget {
    cold_open_and_list: Duration,
    warm_list: Duration,
    presentation_all_views: Duration,
    single_file_reload: Duration,
}

struct Metrics {
    pages: usize,
    tasks: usize,
    cards: usize,
    skipped_pages: Vec<PathBuf>,
    cold_open_and_list: Duration,
    warm_list: Duration,
    presentation_all_views: Duration,
    single_file_reload: Duration,
}

fn task_signature(tasks: &[Task]) -> Vec<(String, TaskMarker, String)> {
    let mut sig: Vec<_> = tasks
        .iter()
        .map(|task| (task.id().to_string(), task.status, task.title.clone()))
        .collect();
    sig.sort();
    sig
}

fn verify_presentation_invariants(tasks: &[Task], today: NaiveDate) -> Duration {
    let horizon = Horizon::default();

    let start = Instant::now();
    let lookup = task_lookup(tasks);
    assert!(lookup.len() <= tasks.len());

    for view in ALL_VIEWS {
        let visible: Vec<usize> = tasks
            .iter()
            .enumerate()
            .filter_map(|(index, task)| view.includes(task, today, horizon).then_some(index))
            .collect();
        let visible_set: HashSet<usize> = visible.iter().copied().collect();

        let hierarchy = task_hierarchy(tasks, &visible);
        assert_eq!(hierarchy.len(), visible.len(), "hierarchy size in {view:?}");

        let mut parent_edges = 0usize;
        let mut child_count_sum = 0usize;
        for (&index, node) in &hierarchy {
            assert!(visible_set.contains(&index));
            child_count_sum += node.children;
            if let Some(parent) = node.parent {
                parent_edges += 1;
                assert!(
                    visible_set.contains(&parent),
                    "visible parent missing in {view:?}"
                );
                assert_ne!(parent, index, "self-parent cycle in {view:?}");
                assert!(
                    hierarchy[&parent].depth < node.depth,
                    "parent depth must be strictly less than child depth in {view:?}"
                );
            } else {
                assert_eq!(node.depth, 0);
            }
            if let Some((done, total)) = node.progress {
                assert!(total > 0 && done <= total);
            }
        }
        assert_eq!(child_count_sum, parent_edges);

        let mut grouped: BTreeMap<Group, Vec<usize>> = BTreeMap::new();
        for &index in &visible {
            grouped
                .entry(task_group(view, &tasks[index], today, horizon))
                .or_default()
                .push(index);
        }
        let nested = nest_task_groups(tasks, grouped.into_iter().collect(), &hierarchy);
        let mut seen = HashSet::with_capacity(visible.len());
        for (_, indices) in &nested {
            assert!(!indices.is_empty());
            for &index in indices {
                assert!(
                    seen.insert(index),
                    "duplicate index {index} after nest_task_groups in {view:?}"
                );
            }
        }
        assert_eq!(
            seen.len(),
            visible.len(),
            "nest_task_groups dropped or added tasks in {view:?}"
        );

        let previews = row_previews(tasks, &visible);
        assert_eq!(previews.len(), visible.len());
        for lines in previews.values() {
            for line in lines {
                assert!(line.level >= 1, "preview level must be >= 1 in {view:?}");
                if let Some(child_idx) = line.task {
                    assert!(
                        !visible_set.contains(&child_idx),
                        "preview duplicated a visible task row in {view:?}"
                    );
                }
            }
        }
    }

    let buckets = calendar_buckets(tasks.iter().enumerate());
    for entries in buckets.values() {
        for &(index, _) in entries {
            assert!(calendar_shows(&tasks[index]));
        }
    }

    let count = |view: View| {
        tasks
            .iter()
            .filter(|task| view.includes(task, today, horizon))
            .count()
    };
    let [today_count, ..] = View::PLAN_ROWS.map(count);
    assert!(count(View::Overdue) <= today_count);

    for task in tasks {
        if completed_in_view(View::Today, task, today, task.logbook_time(), horizon) {
            assert!(matches!(
                status_group(task.status),
                TaskMarker::Done | TaskMarker::Canceled
            ));
        }
    }

    for query in ["", "task", "project", "#focus", "nonexistent_term_xyz"] {
        let search = TaskSearch::new(query);
        let matches = tasks.iter().filter(|task| search.matches(task)).count();
        if query.is_empty() {
            assert_eq!(matches, tasks.len());
        }
    }

    start.elapsed()
}

fn verify_graph_pipeline(root: &Path, today: NaiveDate, budget: &Budget) -> Metrics {
    let index_dir = tempfile::tempdir().unwrap();
    let index_path = index_dir.path().join("index.sqlite");

    let cold_start = Instant::now();
    let mut store = TaskStore::open_at(root, &index_path).expect("open_at should succeed");
    let tasks = store
        .list(today, false)
        .expect("initial list should succeed");
    let cold_open_and_list = cold_start.elapsed();

    let skipped_pages: Vec<PathBuf> = store.skipped_pages().map(Path::to_path_buf).collect();

    let warm_start = Instant::now();
    let warm_tasks = store.list(today, false).expect("warm list should succeed");
    let warm_list = warm_start.elapsed();
    assert_eq!(
        task_signature(&tasks),
        task_signature(&warm_tasks),
        "warm list must match initial list"
    );

    let refreshed_tasks = store
        .list(today, true)
        .expect("refresh list should succeed");
    assert_eq!(
        task_signature(&tasks),
        task_signature(&refreshed_tasks),
        "CheckNow refresh must match initial list when files are unchanged"
    );

    let pages = store.pages().expect("pages() should succeed");
    for page in pages.iter().take(10) {
        let _ = store
            .backlinks(&page.name)
            .expect("backlinks() should succeed");
    }

    let review_now: ZonedDateTime = "2026-07-14T12:00:00Z[UTC]".parse().unwrap();
    let deck = store.cards(&review_now).expect("cards() should succeed");
    for card in deck.cards.iter().take(20) {
        assert!(!card.page.is_empty());
        let _ = deck.preview(card, 3, &review_now);
    }

    let presentation_all_views = verify_presentation_invariants(&tasks, today);

    // Measure incremental single-file reload on a copy of one page without mutating `root`.
    let rel_page = fs::read_dir(root.join("pages"))
        .ok()
        .and_then(|mut entries| {
            entries.find_map(|entry| {
                let path = entry.ok()?.path();
                (path.extension().and_then(|ext| ext.to_str()) == Some("md"))
                    .then(|| {
                        path.file_name()
                            .map(|name| PathBuf::from("pages").join(name))
                    })
                    .flatten()
            })
        })
        .expect("graph must have at least one markdown file under pages/");

    let reload_start = Instant::now();
    let unchanged = store
        .reload_paths(today, std::slice::from_ref(&rel_page))
        .expect("reload_paths on unchanged page should succeed");
    let single_file_reload = reload_start.elapsed();
    assert!(
        unchanged.is_none(),
        "reload_paths on an unchanged file should short-circuit with None"
    );

    assert!(
        cold_open_and_list <= budget.cold_open_and_list,
        "cold open+list took {cold_open_and_list:?}, budget {:?}",
        budget.cold_open_and_list
    );
    assert!(
        warm_list <= budget.warm_list,
        "warm list took {warm_list:?}, budget {:?}",
        budget.warm_list
    );
    assert!(
        presentation_all_views <= budget.presentation_all_views,
        "presentation across all views took {presentation_all_views:?}, budget {:?}",
        budget.presentation_all_views
    );
    assert!(
        single_file_reload <= budget.single_file_reload,
        "single-file reload_paths took {single_file_reload:?}, budget {:?}",
        budget.single_file_reload
    );

    Metrics {
        pages: pages.len(),
        tasks: tasks.len(),
        cards: deck.cards.len(),
        skipped_pages,
        cold_open_and_list,
        warm_list,
        presentation_all_views,
        single_file_reload,
    }
}

fn generate_large_synthetic_graph(root: &Path, page_count: usize, journal_count: usize) {
    let pages_dir = root.join("pages");
    let journals_dir = root.join("journals");
    let logseq_dir = root.join("logseq");
    fs::create_dir_all(&pages_dir).unwrap();
    fs::create_dir_all(&journals_dir).unwrap();
    fs::create_dir_all(&logseq_dir).unwrap();
    fs::write(
        logseq_dir.join("config.edn"),
        "{:meta/version 1\n :preferred-workflow :todo\n :journal/page-title-format \"yyyy_MM_dd\"}\n",
    )
    .unwrap();

    let markers = [
        "TODO", "DOING", "DONE", "WAITING", "LATER", "NOW", "CANCELED",
    ];
    let priorities = ["[#A] ", "[#B] ", "[#C] ", ""];

    for page in 0..page_count {
        let mut content = String::with_capacity(1024);
        writeln!(content, "title:: Page-{page:04}").unwrap();
        writeln!(content, "tags:: #project, #batch-{}", page % 10).unwrap();
        let marker = markers[page % markers.len()];
        let prio = priorities[page % priorities.len()];
        let day = (page % 28) + 1;
        let month = if page % 3 == 0 { 7 } else { 8 };
        writeln!(
            content,
            "- {marker} {prio}Root task {page} #focus [[Page-{:04}]]",
            (page + 1) % page_count
        )
        .unwrap();
        if page % 2 == 0 {
            writeln!(content, "  SCHEDULED: <2026-{month:02}-{day:02} +1w>").unwrap();
        } else {
            writeln!(content, "  DEADLINE: <2026-{month:02}-{day:02}>").unwrap();
        }
        if marker == "DONE" {
            writeln!(
                content,
                "  :LOGBOOK:\n  * State \"DONE\" from \"TODO\" [2026-07-{:02} Tue 10:00]\n  :END:",
                (page % 13) + 1
            )
            .unwrap();
        }
        writeln!(content, "  - Note under root task {page}").unwrap();
        writeln!(
            content,
            "  - TODO Subtask {page}.1\n    - Nested detail {page}.1.1"
        )
        .unwrap();
        writeln!(content, "    - DONE Subtask {page}.1.2").unwrap();

        if page % 15 == 0 {
            writeln!(
                content,
                "- Flashcard prompt {page} #card\n  - Flashcard answer {page}\n    - Extra nuance"
            )
            .unwrap();
        }
        if page % 20 == 0 {
            writeln!(
                content,
                "- Code sample\n  #+BEGIN_SRC rust\n  fn sample_{page}() {{ let _ = \"TODO not a task\"; }}\n  #+END_SRC"
            )
            .unwrap();
        }
        for note in 0..4 {
            let target = (page + note + 1) % page_count;
            writeln!(content, "- Reference {page}/{note} to [[Page-{target:04}]]").unwrap();
        }
        fs::write(pages_dir.join(format!("Page-{page:04}.md")), content).unwrap();
    }

    // Include tricky real-world edge cases: an empty page and duplicate durable ids.
    fs::write(pages_dir.join("Empty.md"), "").unwrap();
    fs::write(
        pages_dir.join("DuplicateIds.md"),
        "- TODO Dup A\n  id:: 99999999-9999-9999-9999-999999999999\n- TODO Dup B\n  id:: 99999999-9999-9999-9999-999999999999\n",
    )
    .unwrap();

    let base_day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
    for offset in 0..journal_count {
        let day = base_day + chrono::Days::new(offset as u64);
        let mut content = String::new();
        writeln!(content, "- TODO Journal task for {day}").unwrap();
        writeln!(content, "- DOING Active journal item {offset}").unwrap();
        writeln!(
            content,
            "- Note linking [[Page-{:04}]]",
            offset % page_count
        )
        .unwrap();
        fs::write(
            journals_dir.join(format!("{}.md", day.format("%Y_%m_%d"))),
            content,
        )
        .unwrap();
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if entry.file_type().unwrap().is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

#[test]
fn synthetic_large_graph_stability_and_performance_regression() {
    const PAGES: usize = 500;
    const JOURNALS: usize = 50;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    generate_large_synthetic_graph(&root, PAGES, JOURNALS);

    let today = NaiveDate::from_ymd_opt(2026, 7, 14).unwrap();
    let budget = Budget {
        cold_open_and_list: Duration::from_secs(30),
        warm_list: Duration::from_secs(5),
        presentation_all_views: Duration::from_secs(5),
        single_file_reload: Duration::from_secs(2),
    };

    let metrics = verify_graph_pipeline(&root, today, &budget);
    assert!(
        metrics.skipped_pages.is_empty(),
        "unexpected skipped pages: {:?}",
        metrics.skipped_pages
    );
    // 500 pages * 3 tasks + 2 duplicate-id tasks + 50 journals * 2 tasks = 1,602 tasks.
    assert_eq!(metrics.tasks, PAGES * 3 + 2 + JOURNALS * 2);
    assert!(metrics.cards >= PAGES / 15);

    // Exercise incremental single-file modify, add, delete, edit, undo, and create_task on the large graph.
    let mut store = TaskStore::open_at(&root, &tmp.path().join("mutation.sqlite")).unwrap();
    let initial = store.list(today, false).unwrap();
    assert_eq!(initial.len(), metrics.tasks);

    // 1. Single-file modification via reload_paths.
    let target_rel = PathBuf::from("pages/Page-0000.md");
    let target_abs = root.join(&target_rel);
    let original_text = fs::read_to_string(&target_abs).unwrap();
    fs::write(
        &target_abs,
        original_text.replace("Root task 0", "Updated root task 0"),
    )
    .unwrap();
    let reload_start = Instant::now();
    let updated = store
        .reload_paths(today, std::slice::from_ref(&target_rel))
        .unwrap()
        .expect("modified page should trigger reload");
    let modify_reload_elapsed = reload_start.elapsed();
    assert_eq!(updated.len(), initial.len());
    assert!(
        updated
            .iter()
            .any(|task| task.title.contains("Updated root task 0"))
    );
    assert!(
        modify_reload_elapsed < Duration::from_secs(5),
        "single-file modified reload took {modify_reload_elapsed:?}"
    );

    // 2. Add a new page and reload only that path.
    let added_rel = PathBuf::from("pages/AddedLargeGraphPage.md");
    fs::write(root.join(&added_rel), "- TODO Brand new regression task\n").unwrap();
    let after_add = store
        .reload_paths(today, std::slice::from_ref(&added_rel))
        .unwrap()
        .expect("added page should trigger reload");
    assert_eq!(after_add.len(), initial.len() + 1);
    assert!(
        after_add
            .iter()
            .any(|task| task.title == "Brand new regression task")
    );

    // 3. Delete the added page and reload only that path.
    fs::remove_file(root.join(&added_rel)).unwrap();
    let after_delete = store
        .reload_paths(today, std::slice::from_ref(&added_rel))
        .unwrap()
        .expect("deleted page should trigger reload");
    assert_eq!(after_delete.len(), initial.len());

    // 4. Edit + Undo round-trip on a task in the large graph.
    let todo_task = after_delete
        .iter()
        .find(|task| task.page() == "Page-0000" && task.status == TaskMarker::Todo)
        .unwrap()
        .clone();
    let target_pos = (todo_task.page().to_owned(), todo_task.block_position());
    let undo = store
        .edit(&todo_task, Change::Complete)
        .unwrap()
        .expect("completing a TODO task should yield undo state");
    let after_done = store.list(today, false).unwrap();
    assert_eq!(after_done.len(), initial.len());
    assert_eq!(
        after_done
            .iter()
            .find(|task| (task.page(), task.block_position())
                == (target_pos.0.as_str(), target_pos.1))
            .unwrap()
            .status,
        TaskMarker::Done
    );
    store
        .edit(&todo_task, Change::Undo(Box::new(undo)))
        .unwrap();
    let after_undo = store.list(today, false).unwrap();
    assert_eq!(
        after_undo
            .iter()
            .find(|task| (task.page(), task.block_position())
                == (target_pos.0.as_str(), target_pos.1))
            .unwrap()
            .status,
        TaskMarker::Todo
    );

    // 5. Priority edit + create_task on a journal day.
    let target = after_undo
        .iter()
        .find(|task| (task.page(), task.block_position()) == (target_pos.0.as_str(), target_pos.1))
        .unwrap()
        .clone();
    store
        .edit(&target, Change::Priority(Some(Priority::A)))
        .unwrap();
    let created = store
        .create_task(
            NewTaskParent::Journal(today),
            "Large graph created task",
            TaskMarker::Todo,
            today,
        )
        .unwrap();
    let after_create = store.list(today, false).unwrap();
    assert_eq!(after_create.len(), initial.len() + 1);
    assert!(
        after_create
            .iter()
            .any(|task| task.reference_id() == created.id)
    );
}

#[test]
#[ignore = "requires LOGSEQ_PUBLIC_GRAPH pointing to a large public graph such as logseq/docs"]
fn public_graph_regression() {
    let graph_path = std::env::var("LOGSEQ_PUBLIC_GRAPH").expect(
        "set LOGSEQ_PUBLIC_GRAPH to a local checkout of a public graph such as logseq/docs",
    );
    let source = PathBuf::from(graph_path);
    assert!(
        source.join("pages").is_dir(),
        "LOGSEQ_PUBLIC_GRAPH ({}) must contain a pages/ directory",
        source.display()
    );

    let today = NaiveDate::from_ymd_opt(2026, 7, 14).unwrap();
    let budget = Budget {
        cold_open_and_list: Duration::from_secs(30),
        warm_list: Duration::from_secs(5),
        presentation_all_views: Duration::from_secs(5),
        single_file_reload: Duration::from_secs(2),
    };

    let metrics = verify_graph_pipeline(&source, today, &budget);
    println!(
        "public graph ({}): {} pages, {} tasks, {} cards, {} skipped | cold={:?}, warm={:?}, views={:?}, reload={:?}",
        source.display(),
        metrics.pages,
        metrics.tasks,
        metrics.cards,
        metrics.skipped_pages.len(),
        metrics.cold_open_and_list,
        metrics.warm_list,
        metrics.presentation_all_views,
        metrics.single_file_reload,
    );
    assert!(
        metrics.pages >= 100,
        "expected a large public graph (>= 100 pages), found {}",
        metrics.pages
    );
    assert!(
        metrics.skipped_pages.is_empty(),
        "unexpected skipped pages in public graph: {:?}",
        metrics.skipped_pages
    );

    // Also verify incremental reloads and task edits on a throwaway copy of the public graph.
    let tmp = tempfile::tempdir().unwrap();
    let copy_root = tmp.path().join("graph");
    copy_dir_recursive(&source, &copy_root);
    let mut store = TaskStore::open_at(&copy_root, &tmp.path().join("copy.sqlite")).unwrap();
    let before = store.list(today, false).unwrap();

    let extra_rel = PathBuf::from("pages/RegressionSmokePage.md");
    fs::write(
        copy_root.join(&extra_rel),
        "- TODO Public graph smoke task\n",
    )
    .unwrap();
    let reload_start = Instant::now();
    let after_add = store
        .reload_paths(today, std::slice::from_ref(&extra_rel))
        .unwrap()
        .expect("new page in public graph copy should reload");
    let reload_elapsed = reload_start.elapsed();
    assert_eq!(after_add.len(), before.len() + 1);
    assert!(
        reload_elapsed <= Duration::from_secs(5),
        "incremental reload on public graph copy took {reload_elapsed:?}"
    );

    fs::remove_file(copy_root.join(&extra_rel)).unwrap();
    let after_delete = store
        .reload_paths(today, std::slice::from_ref(&extra_rel))
        .unwrap()
        .expect("deleted page in public graph copy should reload");
    assert_eq!(after_delete.len(), before.len());

    if let Some(active_task) = after_delete
        .iter()
        .find(|task| matches!(task.status, TaskMarker::Todo | TaskMarker::Later))
        .cloned()
    {
        let pos = (
            active_task.page().to_owned(),
            active_task.block_position(),
            active_task.status,
        );
        let undo = store
            .edit(&active_task, Change::Complete)
            .unwrap()
            .expect("completing a public-graph task should yield undo state");
        let after_done = store.list(today, false).unwrap();
        assert_eq!(after_done.len(), before.len());
        store
            .edit(&active_task, Change::Undo(Box::new(undo)))
            .unwrap();
        let after_undo = store.list(today, false).unwrap();
        assert_eq!(
            after_undo
                .iter()
                .find(|task| (task.page(), task.block_position()) == (pos.0.as_str(), pos.1))
                .unwrap()
                .status,
            pos.2
        );
    }
}
