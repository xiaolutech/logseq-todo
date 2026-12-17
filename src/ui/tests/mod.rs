//! App-level tests: the work queue, the editor lifecycle and the rows a view shows.

mod about;
mod block_text;
mod cards;
mod chrome;
mod completed;
mod concurrent;
mod editor;
mod focus;
mod leave;
mod notices;
mod performance;
mod queue;
mod release_notes;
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

    for (dark, next_theme) in [
        (false, Some(Theme::Dark)),
        (true, Some(Theme::Light)),
        (false, None),
    ] {
        let config = Config::load_from(&file);
        let saved = file.clone();
        let (view, mut window) = window_view(cx, |window, cx| {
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
            if let Some(theme) = next_theme {
                view.update(cx, |app, cx| app.set_theme(theme, window, cx));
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
        let (view, mut window) = window_view(cx, |window, cx| {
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

/// Opens a window rooted on `build_root_view` and returns the view and its [`gpui::VisualTestContext`].
///
/// Not [`gpui::TestAppContext::add_window_view`]: that leaks its context until the app's `quit`,
/// which the `#[gpui::test]` teardown never calls, so every windowed test would keep its whole
/// app alive for the rest of the run. Each one holds its SQLite index open, and the `ui::tests`
/// module has enough windows to exceed the 256 file descriptors macOS grants a process by default.
/// Owned here, the context drops with the test and releases the app and its index.
fn window_view<F, V>(
    cx: &mut gpui::TestAppContext,
    build_root_view: F,
) -> (Entity<V>, gpui::VisualTestContext)
where
    F: FnOnce(&mut gpui::Window, &mut Context<V>) -> V,
    V: 'static + gpui::Render,
{
    window_view_sized(cx, None, build_root_view)
}

/// Open a window the test controls the size of, so a layout question can be asked at the size the
/// app actually runs at instead of at whatever the headless display happens to be.
fn window_view_sized<F, V>(
    cx: &mut gpui::TestAppContext,
    size: Option<gpui::Size<gpui::Pixels>>,
    build_root_view: F,
) -> (Entity<V>, gpui::VisualTestContext)
where
    F: FnOnce(&mut gpui::Window, &mut Context<V>) -> V,
    V: 'static + gpui::Render,
{
    cx.update(crate::ui::init);
    let window = match size {
        Some(size) => cx.open_window(size, build_root_view),
        None => cx.add_window(build_root_view),
    };
    let view = window.root(cx).unwrap();
    let window = gpui::VisualTestContext::from_window(window.into(), cx);
    window.run_until_parked();
    (view, window)
}

/// Opens an empty window the way [`window_view`] opens a rooted one.
fn empty_window(cx: &mut gpui::TestAppContext) -> gpui::VisualTestContext {
    window_view(cx, |_, _| gpui::Empty).1
}

/// Loads `source` into a temporary graph and opens it in the app, rendering once.
fn open_graph(
    cx: &mut gpui::TestAppContext,
    source: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    open_graph_fixture(cx, source, None, Locale::resolve(None))
}

/// Opens a graph in one language, so copy can be read without asking the machine what it speaks.
fn open_graph_in(
    cx: &mut gpui::TestAppContext,
    locale: Locale,
    source: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    open_graph_fixture(cx, source, None, locale)
}

/// The catalog for `code`, so a copy assertion does not depend on the machine's own language.
fn locale(code: &str) -> Locale {
    Locale::available()
        .find(|locale| locale.code() == code)
        .expect("the catalog exists")
}

/// Opens the graph under [`gpui_component::Root`], the way `main.rs` opens the real window.
///
/// `Root` defers its notification layer, and a deferred element only survives a frame that draws
/// it in the same pass. `VisualTestContext::draw` clears the element arena before the window's next
/// draw reaches that element, so a window rooted after the fact panics; building the window rooted
/// and letting it draw itself keeps the tests on the path production runs.
fn open_rooted_graph(
    cx: &mut gpui::TestAppContext,
    source: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    let (tmp, store, tasks, root) = fixture(source);
    cx.update(gpui_component::init);
    let mut app = None;
    let (_, window) = window_view(cx, |window, cx| {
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
    std::fs::write(page_path(tmp), source).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let today = app.today;
            let tasks = app.store.as_mut().unwrap().list(today, true).unwrap();
            app.apply_external(tasks, cx);
        });
    });
    // Draw the window's own element, not the view: a window rooted under
    // `gpui_component::Root` lays its view out in a second frame, and drawing the view here would
    // leave that frame holding an arena this draw cleared.
    window.update(|window, cx| window.draw(cx).clear(cx));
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

/// The conflict-recovery draft the app holds for the first listed task, tagged the way a refused
/// title save tags it: its text, task and the graph currently open.
fn draft_for_first_task(app: &TodoApp, text: &str) -> RecoveredDraft {
    RecoveredDraft {
        graph: app.root.clone().expect("a graph is open"),
        task: app.tasks[0].id().clone(),
        text: text.to_owned(),
        edit: u64::MAX,
    }
}

/// The draft held for `task`, as a test reads it.
fn held_draft<'a>(app: &'a TodoApp, task: &TaskId) -> Option<&'a RecoveredDraft> {
    app.recovered_drafts
        .iter()
        .find(|draft| &draft.task == task)
}

/// Every held draft's text, in the order the conflicts happened.
fn held_draft_texts(app: &TodoApp) -> Vec<String> {
    app.recovered_drafts
        .iter()
        .map(|draft| draft.text.clone())
        .collect()
}

/// Whether the last painted frame contains the control with this element id.
fn painted(window: &mut gpui::VisualTestContext, id: &'static str) -> bool {
    window.update(|window, _| gpui_base::test_support::find(window, &[], &id.into()).is_some())
}

/// The graph [`graph`] wrote, opened in a window of a chosen size.
///
/// A layout question asked at the headless display's size answers a question about a window nobody
/// runs; this keeps the test on the app's own 1120 × 740.
fn open_graph_sized(
    cx: &mut gpui::TestAppContext,
    source: &str,
    width: f32,
    height: f32,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    open_graph_fixture(
        cx,
        source,
        Some(gpui::size(px(width), px(height))),
        Locale::resolve(None),
    )
}

fn open_graph_fixture(
    cx: &mut gpui::TestAppContext,
    source: &str,
    window_size: Option<gpui::Size<gpui::Pixels>>,
    locale: Locale,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    use gpui::{point, size};

    let (tmp, store, tasks, root) = fixture(source);
    cx.update(gpui_component::init);
    let (view, mut window) = window_view_sized(cx, window_size, |window, cx| {
        let mut app = TodoApp::with_clock(locale, fixture_clock, window, cx);
        app.store = Some(store);
        app.root = Some(root);
        app.tasks = tasks;
        app
    });
    window.draw(
        point(px(0.), px(0.)),
        window_size.unwrap_or_else(|| size(px(1120.), px(740.))),
        |_, _| view.clone().into_element(),
    );
    (tmp, view, window)
}
