//! App-level tests: the work queue, the editor lifecycle and the rows a view shows.

mod editor;
mod focus;
mod notices;
mod performance;
mod queue;
mod rollover;
mod rows;
mod settings;
mod watcher;

use std::collections::HashMap;

use chrono::Local;
use gpui::{AppContext as _, Entity, IntoElement as _};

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
    graph_root(tmp).join("pages/Tasks.md")
}

/// The root of the graph [`graph`] wrote.
fn graph_root(tmp: &tempfile::TempDir) -> std::path::PathBuf {
    tmp.path().join("graph")
}

/// The graph [`graph`] wrote, its tasks as the fixture day sees them, and its root.
fn fixture(source: &str) -> (tempfile::TempDir, TaskStore, Vec<Task>, std::path::PathBuf) {
    let (tmp, mut store) = graph(source);
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    let root = graph_root(&tmp);
    (tmp, store, tasks, root)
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

fn fixture_clock() -> chrono::DateTime<Local> {
    NaiveDate::from_ymd_opt(2026, 12, 1)
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .unwrap()
}

#[gpui::test]
fn restores_theme_when_reopening_the_app(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("config.json");
    cx.update(gpui_component::init);

    for (dark, toggle) in [(false, true), (true, true), (false, false)] {
        let config = Config::load_from(&file);
        let saved = file.clone();
        let (view, window) = cx.add_window_view(|window, cx| {
            TodoApp::with_config(
                Locale::resolve(None),
                fixture_clock,
                config,
                Some(saved),
                window,
                cx,
            )
        });
        window.update(|window, cx| {
            assert_eq!(view.read(cx).dark, dark);
            assert_eq!(gpui_component::Theme::global(cx).is_dark(), dark);
            if toggle {
                view.update(cx, |app, cx| app.toggle_theme(window, cx));
            }
        });
    }
    assert!(!Config::load_from(&file).theme.is_dark(false));
}

#[gpui::test]
fn restores_density_when_reopening_the_app(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("config.json");
    cx.update(gpui_component::init);

    for (compact, toggle) in [(false, true), (true, true), (false, false)] {
        let config = Config::load_from(&file);
        let saved = file.clone();
        let (view, window) = cx.add_window_view(|window, cx| {
            TodoApp::with_config(
                Locale::resolve(None),
                fixture_clock,
                config,
                Some(saved),
                window,
                cx,
            )
        });
        window.update(|_, cx| {
            assert_eq!(view.read(cx).compact, compact);
            if toggle {
                view.update(cx, TodoApp::toggle_density);
            }
        });
    }
    assert_eq!(Config::load_from(&file).density, Density::Comfortable);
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
    use gpui::{point, size};

    let (tmp, store, tasks, root) = fixture(source);
    cx.update(gpui_component::init);
    let (view, window) = cx.add_window_view(|window, cx| {
        let mut app = TodoApp::with_clock(Locale::resolve(None), fixture_clock, window, cx);
        app.store = Some(store);
        app.root = Some(root);
        app.tasks = tasks;
        app
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    (tmp, view, window)
}

/// Opens the graph under [`gpui_component::Root`], the way `main.rs` opens the real window.
///
/// `Root` defers its notification layer, and a deferred element only survives a frame that draws
/// it in the same pass. `VisualTestContext::draw` clears the element arena before the window's next
/// draw reaches that element, so a window rooted after the fact panics; building the window rooted
/// and letting it draw itself keeps the tests on the path production runs.
fn open_rooted_graph<'a>(
    cx: &'a mut gpui::TestAppContext,
    source: &str,
) -> (
    tempfile::TempDir,
    Entity<TodoApp>,
    &'a mut gpui::VisualTestContext,
) {
    let (tmp, store, tasks, root) = fixture(source);
    cx.update(gpui_component::init);
    let mut app = None;
    let (_, window) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut app = TodoApp::with_clock(Locale::resolve(None), fixture_clock, window, cx);
            app.store = Some(store);
            app.root = Some(root);
            app.tasks = tasks;
            app
        });
        app = Some(view.clone());
        gpui_component::Root::new(view, window, cx)
    });
    window.run_until_parked();
    (tmp, app.expect("the app entity"), window)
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
        view.clone().into_element()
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
