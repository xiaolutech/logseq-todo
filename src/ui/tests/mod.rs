//! App-level tests: the work queue, the editor lifecycle and the rows a view shows.

mod editor;
mod performance;
mod queue;
mod rollover;
mod rows;
mod watcher;

use std::collections::HashMap;

use gpui::Entity;

use super::*;

/// Writes `source` to a temporary graph and opens it. The graph lives in a `graph/`
/// subdirectory and its SQLite index sits beside it, so an index never lands in a directory the
/// scanner reads as a graph, nor in the user's cache directory.
fn graph(source: &str) -> (tempfile::TempDir, TaskStore) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("graph");
    let pages = root.join("pages");
    std::fs::create_dir_all(&pages).unwrap();
    std::fs::write(pages.join("Tasks.md"), source).unwrap();
    let store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
    (tmp, store)
}

/// The page [`graph`] wrote, for tests that read or rewrite it.
fn page_path(tmp: &tempfile::TempDir) -> std::path::PathBuf {
    tmp.path().join("graph/pages/Tasks.md")
}

/// Every task in the shared test page carries a durable id, so its identity survives reorders.
fn durable_page(alpha: &str) -> String {
    format!(
        concat!(
            "- DOING {alpha}\n  id:: 61111111-1111-1111-1111-111111111111\n",
            "- DOING beta\n  id:: 62222222-2222-2222-2222-222222222222\n",
            "- DOING gamma\n  id:: 63333333-3333-3333-3333-333333333333\n",
        ),
        alpha = alpha
    )
}

fn reordered_page() -> String {
    concat!(
        "- DOING gamma\n  id:: 63333333-3333-3333-3333-333333333333\n",
        "- DOING alpha\n  id:: 61111111-1111-1111-1111-111111111111\n",
        "- DOING beta\n  id:: 62222222-2222-2222-2222-222222222222\n",
    )
    .to_owned()
}

/// Loads `source` into a temporary graph and opens it in the app, rendering once.
fn open_graph<'a>(
    cx: &'a mut gpui::TestAppContext,
    source: &str,
) -> (
    tempfile::TempDir,
    Entity<TodoApp>,
    &'a mut gpui::VisualTestContext,
) {
    use gpui::{AppContext as _, point, size};

    let (tmp, mut store) = graph(source);
    let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let tasks = store.list(today, false).unwrap();
    cx.update(gpui_component::init);
    let window = cx.add_empty_window();
    let view = window.update(|window, cx| {
        cx.new(|cx| {
            let mut app = TodoApp::new(Locale::load(), window, cx);
            app.store = Some(store);
            app.tasks = tasks;
            app.today = today;
            app
        })
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    (tmp, view, window)
}

/// Rewrites the page and pushes the reloaded tasks through the external-refresh path.
fn refresh(
    tmp: &tempfile::TempDir,
    source: &str,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
) {
    use gpui::{point, size};

    std::fs::write(page_path(tmp), source).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let today = app.today;
            let tasks = app.store.as_mut().unwrap().list(today, true).unwrap();
            app.apply_external(tasks, cx);
        });
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
}

fn ids_by_title(
    window: &mut gpui::VisualTestContext,
    view: &Entity<TodoApp>,
) -> HashMap<String, TaskId> {
    window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .map(|task| (task.title.clone(), task.id().clone()))
            .collect()
    })
}
