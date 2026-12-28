use std::{
    fmt::Write as _,
    hint::black_box,
    time::{Duration, Instant},
};

use chrono::{Datelike, Local, TimeZone};
use gpui::{AppContext as _, Render};
use logseq_graph::domain::TaskMarker;

use super::*;

fn report(label: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1e3;
    println!(
        "{label}: n={}, p50={:.2} ms, p95={:.2} ms",
        samples.len(),
        percentile(50),
        percentile(95)
    );
}

#[gpui::test]
#[ignore = "release-mode measurement; generates 5,000 synthetic pages"]
fn large_graph_pipeline(cx: &mut gpui::TestAppContext) {
    const PAGES: usize = 5_000;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("graph");
    let pages = root.join("pages");
    std::fs::create_dir_all(&pages).unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 14, 12, 0, 0).unwrap();
    for page in 0..PAGES {
        let mut source = format!(
            "- TODO Task {page} A\n  SCHEDULED: <2026-07-{:02}>\n- Project {page}\n",
            page % 30 + 1,
        );
        let marker = ["DOING", "DONE", "TODO", "DONE"][page % 4];
        writeln!(source, "  - {marker} Task {page} B").unwrap();
        if marker == "DONE" {
            let date = now.date_naive().with_day((page % 13 + 1) as u32).unwrap();
            writeln!(
                source,
                "    :LOGBOOK:\n    * State \"DONE\" from \"TODO\" [{date} {} 12:00]\n    :END:",
                date.format("%a")
            )
            .unwrap();
        }
        for block in 0..7 {
            let target = (page + block + 1) % PAGES;
            writeln!(source, "- Note {page}/{block} with [[Page-{target:04}]]").unwrap();
        }
        std::fs::write(pages.join(format!("Page-{page:04}.md")), source).unwrap();
    }
    println!("{PAGES} pages, {} blocks, {} tasks", PAGES * 10, PAGES * 2);

    let mut initial = Vec::new();
    let (store, tasks) = (0..5)
        .map(|sample| {
            let start = Instant::now();
            let mut store =
                TaskStore::open_at(&root, &temp.path().join(format!("index-{sample}.sqlite")))
                    .unwrap();
            let tasks = store.list(now.date_naive(), false).unwrap();
            initial.push(start.elapsed());
            assert_eq!(tasks.len(), PAGES * 2);
            assert!(
                tasks
                    .iter()
                    .filter(|task| task.status == TaskMarker::Done)
                    .all(|task| task.logbook_time().is_some())
            );
            (store, tasks)
        })
        .last()
        .unwrap();
    report("initial load (fresh SQLite index)", initial);

    cx.update(gpui_component::init);
    let mut window = empty_window(cx);
    let view = window.update(|window, cx| {
        cx.new(|cx| {
            let mut app = TodoApp::with_clock(Locale::resolve(None), move || now, window, cx);
            app.store = Some(store);
            app.root = Some(root.clone());
            app.tasks = tasks;
            app
        })
    });
    window.run_until_parked();
    let relative_page = PathBuf::from("pages/Page-0000.md");
    let original = std::fs::read_to_string(root.join(&relative_page)).unwrap();
    let mut refresh = Vec::new();
    for sample in 0..20 {
        let title = format!("Updated Task {}", "A".repeat(sample + 1));
        let text = original.replace("Task 0 A", &title);
        let start = Instant::now();
        std::fs::write(root.join(&relative_page), text).unwrap();
        window.update(|_, cx| {
            view.update(cx, |app, cx| {
                app.refresh(
                    watch::FileChanges {
                        full: false,
                        paths: [relative_page.clone()].into(),
                        ..Default::default()
                    },
                    cx,
                );
            });
        });
        window.run_until_parked();
        refresh.push(start.elapsed());
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(!app.busy());
            assert_eq!(app.tasks.len(), PAGES * 2);
            assert!(app.tasks.iter().any(|task| task.title == title));
        });
    }
    report(
        "single-file write through app refresh (excluding watcher debounce)",
        refresh,
    );

    for kind in [View::Today, View::Upcoming, View::Status(TaskMarker::Done)] {
        let samples = window.update(|window, cx| {
            view.update(cx, |app, cx| {
                app.switch_view(kind, window, cx);
                black_box(app.render(window, cx));
                (0..30)
                    .map(|_| {
                        let start = Instant::now();
                        black_box(app.render(window, cx));
                        start.elapsed()
                    })
                    .collect()
            })
        });
        report(
            &format!("{kind:?} render preparation (including counts, grouping and sorting)"),
            samples,
        );
    }
}

#[gpui::test]
#[ignore = "requires LOGSEQ_PUBLIC_GRAPH pointing to a large public graph such as logseq/docs"]
fn public_graph_ui_pipeline(cx: &mut gpui::TestAppContext) {
    let graph_path = std::env::var("LOGSEQ_PUBLIC_GRAPH").expect(
        "set LOGSEQ_PUBLIC_GRAPH to a local checkout of a public graph such as logseq/docs",
    );
    let root = PathBuf::from(graph_path);
    let temp = tempfile::tempdir().unwrap();
    let now = Local.with_ymd_and_hms(2026, 7, 14, 12, 0, 0).unwrap();

    let open_start = Instant::now();
    let mut store = TaskStore::open_at(&root, &temp.path().join("index.sqlite")).unwrap();
    let tasks = store.list(now.date_naive(), false).unwrap();
    let open_elapsed = open_start.elapsed();
    assert!(
        open_elapsed <= Duration::from_secs(30),
        "public graph open+list took {open_elapsed:?}"
    );

    cx.update(gpui_component::init);
    let mut window = empty_window(cx);
    let view = window.update(|window, cx| {
        cx.new(|cx| {
            let mut app = TodoApp::with_clock(Locale::resolve(None), move || now, window, cx);
            app.store = Some(store);
            app.root = Some(root.clone());
            app.tasks = tasks;
            app
        })
    });
    window.run_until_parked();

    for kind in [
        View::Today,
        View::Overdue,
        View::Upcoming,
        View::Anytime,
        View::Someday,
        View::Calendar,
        View::Status(TaskMarker::Done),
    ] {
        let samples: Vec<Duration> = window.update(|window, cx| {
            view.update(cx, |app, cx| {
                app.switch_view(kind, window, cx);
                black_box(app.render(window, cx));
                (0..10)
                    .map(|_| {
                        let start = Instant::now();
                        black_box(app.render(window, cx));
                        start.elapsed()
                    })
                    .collect()
            })
        });
        let worst = samples.iter().copied().max().unwrap_or_default();
        assert!(
            worst <= Duration::from_secs(2),
            "rendering {kind:?} on public graph took {worst:?}"
        );
        report(&format!("public graph {kind:?} render"), samples);
    }
}
