//! Leaving the current graph or the app: the save-before-leave guard on graph switch, native
//! window close and update restart.

use super::*;
use crate::ui::session::Leave;

/// A watcher starter that succeeds without a platform watch: opening a graph for real in a test
/// must not wake the deterministic GPUI scheduler from another thread.
fn silent_watch(_: &std::path::Path) -> notify::Result<(watch::Watch, watch::Events)> {
    let (_send, events) = async_channel::unbounded();
    Ok((watch::Watch::stub(), events))
}

/// Point the app's watcher starter at [`silent_watch`] before a test opens a graph for real.
fn stub_watcher(app: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.update(|_, cx| app.update(cx, |app, _| app.watch = silent_watch));
}

/// The graph's committed title as the test page holds it.
fn page_has(tmp: &tempfile::TempDir, text: &str) -> bool {
    std::fs::read_to_string(page_path(tmp))
        .unwrap()
        .contains(text)
}

/// Types `text` into the open Zoom's title field.
fn type_title(app: &Entity<TodoApp>, window: &mut gpui::VisualTestContext, text: &str) {
    window.update(|window, cx| {
        let input = app
            .read(cx)
            .editor
            .as_ref()
            .expect("the Zoom is open")
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    });
}

/// A second graph fixture, with its own store released so the app can open the graph for real.
fn other_graph() -> (tempfile::TempDir, std::path::PathBuf) {
    let (tmp, store, tasks, root) = fixture("- TODO Other graph task\n");
    drop(store);
    drop(tasks);
    (tmp, root)
}

#[gpui::test]
fn switching_graphs_saves_the_zoom_draft_to_the_old_graph_first(cx: &mut gpui::TestAppContext) {
    let (old, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    stub_watcher(&app, &mut window);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    type_title(&app, &mut window, "Book Friday train");

    let (other, other_root) = other_graph();

    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open(other_root.clone(), window, cx));
        let app = app.read(cx);
        assert!(
            matches!(app.leave, Some(Leave::Open(_))),
            "the switch waits for the draft to land"
        );
        assert_eq!(app.root, Some(graph_root(&old)), "still on the old graph");
    });
    assert!(
        !page_has(&old, "Book Friday train"),
        "the switch must not rush ahead of the write"
    );

    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.leave.is_none());
        assert!(app.open_graph_after_save.is_none());
        assert!(
            app.editor.is_none(),
            "the old Zoom does not survive the switch"
        );
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(!app.busy());
        assert_eq!(
            app.root.as_deref(),
            Some(dunce::canonicalize(&other_root).unwrap().as_path()),
            "the switch ran after the write landed"
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "Other graph task"),
            "the new graph's rows are the ones on screen"
        );
    });
    assert!(
        page_has(&old, "Book Friday train"),
        "the draft was written to the graph it belonged to"
    );
    drop(other);
}

#[gpui::test]
fn switching_graphs_stays_on_the_current_graph_when_the_draft_cannot_be_saved(
    cx: &mut gpui::TestAppContext,
) {
    let (old, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    stub_watcher(&app, &mut window);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    type_title(&app, &mut window, "Book Friday train");
    // Logseq changes the same task before the switch writes the draft.
    std::fs::write(
        page_path(&old),
        "- DOING Book Tuesday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();

    let (_other, other_root) = other_graph();
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open(other_root.clone(), window, cx));
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(
            app.root,
            Some(graph_root(&old)),
            "the failed switch stays put"
        );
        assert!(
            app.leave.is_none(),
            "the leave was cancelled, not left hanging"
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "Book Tuesday train"),
            "the current graph's refreshed rows remain"
        );
        assert!(
            !app.tasks
                .iter()
                .any(|task| task.title == "Other graph task")
        );
        assert_eq!(
            held_draft_texts(app),
            ["Book Friday train"],
            "the unsaved title is held for copying, not dropped"
        );
        assert!(app.open_graph_after_save.is_none());
    });
    let page = std::fs::read_to_string(page_path(&old)).unwrap();
    assert!(page.contains("Book Tuesday train"), "{page}");
    assert!(!page.contains("Book Friday train"), "{page}");

    // Asking again while the conflicting draft is still held keeps the current graph too.
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open(other_root, window, cx));
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(app.root, Some(graph_root(&old)));
        assert_eq!(held_draft_texts(app), ["Book Friday train"]);
    });
}

#[gpui::test]
fn switching_graphs_without_a_draft_opens_the_new_graph_at_once(cx: &mut gpui::TestAppContext) {
    let (_old, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    stub_watcher(&app, &mut window);
    let (_other, other_root) = other_graph();

    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open(other_root.clone(), window, cx));
        assert!(
            app.read(cx).leave.is_none(),
            "a clean switch needs no leave state"
        );
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(
            app.root.as_deref(),
            Some(dunce::canonicalize(&other_root).unwrap().as_path())
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "Other graph task")
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn switching_graphs_saves_a_newer_draft_after_an_in_flight_title_save(
    cx: &mut gpui::TestAppContext,
) {
    let (old, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    stub_watcher(&app, &mut window);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    type_title(&app, &mut window, "Book Friday train");
    let (_other, other_root) = other_graph();

    window.update(|window, cx| {
        app.update(cx, |app, cx| {
            assert!(app.save_editor(true, cx));
            assert!(app.in_flight, "the first title write is still running");
        });
        let input = app.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.set_value("Book Saturday train", window, cx)
        });
        app.update(cx, |app, cx| app.open(other_root.clone(), window, cx));
        assert!(matches!(app.read(cx).leave, Some(Leave::Open(_))));
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.leave.is_none());
        assert_eq!(
            app.root.as_deref(),
            Some(dunce::canonicalize(&other_root).unwrap().as_path())
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "Other graph task")
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    let page = std::fs::read_to_string(page_path(&old)).unwrap();
    assert!(page.contains("Book Saturday train"), "{page}");
    assert!(!page.contains("Book Friday train"), "{page}");
}

#[gpui::test]
fn switching_graphs_waits_for_an_in_flight_edit_to_land_in_the_old_graph(
    cx: &mut gpui::TestAppContext,
) {
    let (old, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    stub_watcher(&app, &mut window);
    let (_other, other_root) = other_graph();

    window.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Complete)), cx);
            assert!(app.in_flight, "the completion is still being written");
            app.open(other_root.clone(), window, cx);
            assert!(matches!(app.leave, Some(Leave::Open(_))));
            assert_eq!(app.root, Some(graph_root(&old)));
        });
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.leave.is_none());
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(
            app.root.as_deref(),
            Some(dunce::canonicalize(&other_root).unwrap().as_path())
        );
        assert!(
            app.tasks
                .iter()
                .any(|task| task.title == "Other graph task")
        );
        assert!(!app.tasks.iter().any(|task| task.title == "Book train"));
    });
    // The in-flight completion belonged to the graph the user was looking at when it was issued.
    assert!(page_has(&old, "DONE Book train"));
}

#[gpui::test]
fn closing_a_window_without_unsaved_work_is_allowed_at_once(cx: &mut gpui::TestAppContext) {
    let (_graph, _app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    assert!(
        window.simulate_close(),
        "a window with nothing to write closes without a round trip"
    );

    // An open Zoom whose title still matches its task holds nothing unsaved either.
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    assert!(window.simulate_close());
}

#[gpui::test]
fn closing_the_window_with_an_unsaved_draft_saves_it_before_quitting(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    type_title(&app, &mut window, "Book Friday train");

    assert!(
        !window.simulate_close(),
        "the window stays open until the draft has landed"
    );
    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(matches!(app.leave, Some(Leave::Quit)));
        assert!(!app.quit_completed);
    });

    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(
            app.quit_completed,
            "the window closes once the write landed"
        );
        assert!(app.leave.is_none());
        assert!(app.editor.is_none());
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(page_has(&graph, "Book Friday train"));
}

#[gpui::test]
fn closing_the_window_stays_open_with_the_draft_when_saving_fails(cx: &mut gpui::TestAppContext) {
    let (graph, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    type_title(&app, &mut window, "Book Friday train");
    std::fs::write(
        page_path(&graph),
        "- DOING Book Tuesday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    )
    .unwrap();

    assert!(!window.simulate_close());
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(
            !app.quit_completed,
            "a failed write must keep the window open"
        );
        assert!(app.leave.is_none());
        assert_eq!(held_draft_texts(app), ["Book Friday train"]);
    });

    // Closing again before the conflicting draft is resolved stays open too.
    assert!(!window.simulate_close());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(!app.quit_completed);
        assert_eq!(held_draft_texts(app), ["Book Friday train"]);
    });
}

#[gpui::test]
fn closing_the_window_waits_for_a_queued_edit_before_quitting(cx: &mut gpui::TestAppContext) {
    let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
    window.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Complete)), cx);
        });
        assert!(
            app.read(cx).in_flight,
            "the completion is still being written"
        );
    });

    assert!(!window.simulate_close(), "the queued write is not dropped");
    window.run_until_parked();

    window.update(|_, cx| {
        let app = app.read(cx);
        assert!(app.quit_completed);
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(page_has(&graph, "DONE Book train"));
}

#[gpui::test]
fn a_held_recovered_draft_blocks_leaving_and_reveals_the_draft_notice(
    cx: &mut gpui::TestAppContext,
) {
    let (old, app, mut window) = open_rooted_graph(
        cx,
        "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
    );
    window.update(|_, cx| {
        app.update(cx, |app, _| {
            let task = app.tasks[0].id().clone();
            app.hold_recovered_draft(&task, "Book Friday train".into(), 99);
        });
    });
    let (_other, other_store, other_tasks, other_root) = fixture("- TODO Other graph task\n");
    drop(other_store);
    drop(other_tasks);

    // A page would hide the notice; the refused leave takes the page away so the draft shows.
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open(other_root, window, cx));
        assert!(
            app.read(cx).surface.is_none(),
            "the refused switch reveals the draft notice"
        );
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = app.read(cx);
        assert_eq!(app.root, Some(graph_root(&old)), "the switch is refused");
        assert_eq!(held_draft_texts(app), ["Book Friday train"]);
        assert!(app.leave.is_none());
    });

    assert!(
        !window.simulate_close(),
        "a held draft keeps the window open"
    );
    window.run_until_parked();
    window.update(|_, cx| assert!(!app.read(cx).quit_completed));
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod update_restart {
    use std::{
        cell::{Cell, RefCell},
        path::Path,
        rc::Rc,
    };

    use super::*;
    use crate::ui::updates::Status;

    /// Puts the app in the "installed, waiting to restart" state, with a launch stand-in that
    /// records what would have been started instead of spawning a process.
    fn install_restart(
        app: &Entity<TodoApp>,
        window: &mut gpui::VisualTestContext,
    ) -> (Rc<Cell<usize>>, Rc<RefCell<Option<PathBuf>>>) {
        let launched = Rc::new(Cell::new(0));
        let launch_graph = Rc::new(RefCell::new(None));
        let record = launched.clone();
        let record_graph = launch_graph.clone();
        window.update(|_, cx| {
            app.update(cx, |app, _| {
                app.updates.status = Status::Restart(crate::update::Installed::for_test(), false);
                app.update_restart = Some(Box::new(move |graph| {
                    record.set(record.get() + 1);
                    *record_graph.borrow_mut() = graph.map(Path::to_owned);
                    Ok(())
                }));
            });
        });
        (launched, launch_graph)
    }

    #[gpui::test]
    fn restarting_after_an_update_saves_the_zoom_draft_before_quitting(
        cx: &mut gpui::TestAppContext,
    ) {
        let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
        window.simulate_keystrokes("j e");
        window.run_until_parked();
        type_title(&app, &mut window, "Book Friday train");
        let (launched, launch_graph) = install_restart(&app, &mut window);

        window.update(|_, cx| {
            let app = app.read(cx);
            assert!(
                app.can_restart_update(),
                "an open Zoom no longer disables the restart"
            );
        });
        window.update(|_, cx| {
            app.update(cx, |app, cx| app.restart_after_update(cx));
            assert!(
                matches!(app.read(cx).leave, Some(Leave::Restart)),
                "the restart waits for the draft to land"
            );
        });
        assert_eq!(
            launched.get(),
            0,
            "the new build is not started before the write"
        );

        window.run_until_parked();

        window.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(launched.get(), 1, "the restart ran once the draft landed");
            assert!(app.quit_completed);
            assert!(app.leave.is_none());
            assert!(app.error.is_none(), "{:?}", app.error);
            assert!(matches!(&app.updates.status, Status::Restart(_, false)));
        });
        assert_eq!(
            *launch_graph.borrow(),
            Some(graph_root(&graph)),
            "the restart reopens the graph the window has open"
        );
        assert!(page_has(&graph, "Book Friday train"));
    }

    #[gpui::test]
    fn restarting_after_an_update_stays_put_when_the_draft_cannot_be_saved(
        cx: &mut gpui::TestAppContext,
    ) {
        let (graph, app, mut window) = open_rooted_graph(
            cx,
            "- DOING Book train\n  id:: 61111111-1111-1111-1111-111111111111\n",
        );
        window.simulate_keystrokes("j e");
        window.run_until_parked();
        type_title(&app, &mut window, "Book Friday train");
        std::fs::write(
            page_path(&graph),
            "- DOING Book Tuesday train\n  id:: 61111111-1111-1111-1111-111111111111\n",
        )
        .unwrap();
        let (launched, _) = install_restart(&app, &mut window);

        window.update(|_, cx| {
            app.update(cx, |app, cx| app.restart_after_update(cx));
        });
        window.run_until_parked();

        window.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(launched.get(), 0, "a failed write must not restart the app");
            assert!(!app.quit_completed);
            assert!(app.leave.is_none());
            assert_eq!(held_draft_texts(app), ["Book Friday train"]);
            assert!(
                matches!(&app.updates.status, Status::Restart(_, false)),
                "the failed save is not reported as a failed launch"
            );
            assert!(
                !app.can_restart_update(),
                "a conflicting draft still has to be copied before restarting"
            );
        });

        // Retrying while the recovered draft is still held stays put too.
        window.update(|_, cx| {
            app.update(cx, |app, cx| app.restart_after_update(cx));
        });
        window.run_until_parked();
        window.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(launched.get(), 0);
            assert!(!app.quit_completed);
            assert_eq!(held_draft_texts(app), ["Book Friday train"]);
        });
    }

    #[gpui::test]
    fn restarting_after_an_update_without_a_draft_launches_at_once(cx: &mut gpui::TestAppContext) {
        let (_graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
        let (launched, _) = install_restart(&app, &mut window);

        window.update(|_, cx| {
            app.update(cx, |app, cx| app.restart_after_update(cx));
        });

        window.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(launched.get(), 1);
            assert!(app.quit_completed);
            assert!(app.leave.is_none());
        });
    }

    #[gpui::test]
    fn restarting_from_settings_while_the_editor_is_still_saving_waits_for_the_write(
        cx: &mut gpui::TestAppContext,
    ) {
        let (graph, app, mut window) = open_rooted_graph(cx, "- DOING Book train\n");
        window.simulate_keystrokes("j e");
        window.run_until_parked();
        type_title(&app, &mut window, "Book Friday train");
        let (launched, launch_graph) = install_restart(&app, &mut window);

        // Opening settings closes the Zoom, which queues its draft save.
        window.update(|window, cx| {
            app.update(cx, |app, cx| app.open_settings(window, cx));
        });
        window.update(|_, cx| {
            let app = app.read(cx);
            assert!(app.editor.is_some(), "the Zoom stays until its write lands");
            assert!(app.busy(), "the draft save is in flight");
            assert!(
                app.can_restart_update(),
                "a draft that is being saved no longer disables the restart"
            );
        });

        let restart = window
            .debug_bounds("settings-restart-update")
            .expect("the settings page offers the restart");
        window.simulate_click(restart.center(), gpui::Modifiers::default());
        window.run_until_parked();

        window.update(|_, cx| {
            let app = app.read(cx);
            assert_eq!(launched.get(), 1, "the restart ran after the draft landed");
            assert!(app.quit_completed);
            assert!(app.error.is_none(), "{:?}", app.error);
        });
        assert_eq!(*launch_graph.borrow(), Some(graph_root(&graph)));
        assert!(page_has(&graph, "Book Friday train"));
    }
}
