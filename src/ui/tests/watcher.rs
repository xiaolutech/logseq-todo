use std::time::Duration;

use notify::{Event, EventKind, event::ModifyKind};

use super::*;

mod starters {
    use std::{
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };

    use super::super::watch;

    /// Set when `recording` has been entered, so a test can tell whether a click ran it inline.
    static ENTERED: AtomicBool = AtomicBool::new(false);

    /// Whether `recording` has been entered since the test last cleared it.
    pub(super) fn entered() -> bool {
        ENTERED.swap(false, Ordering::SeqCst)
    }

    /// A watcher start that records it ran, then succeeds without a platform watch behind it.
    pub(super) fn recording(_: &Path) -> notify::Result<(watch::Watch, watch::Events)> {
        ENTERED.store(true, Ordering::SeqCst);
        let (_send, events) = async_channel::unbounded();
        Ok((watch::Watch::stub(), events))
    }

    /// A watcher start that always fails, to exercise watcher health without a real unwatchable
    /// directory.
    pub(super) fn never_starts(_: &Path) -> notify::Result<(watch::Watch, watch::Events)> {
        Err(notify::Error::generic("watcher unavailable in this test"))
    }

    /// A watcher start that succeeds without a platform watch behind it: a native watcher wakes
    /// the GPUI test scheduler from its own thread, which the scheduler rejects as
    /// nondeterministic.
    pub(super) fn starts(_: &Path) -> notify::Result<(watch::Watch, watch::Events)> {
        let (_send, events) = async_channel::unbounded();
        Ok((watch::Watch::stub(), events))
    }
}

use starters::{entered, never_starts, recording};

#[gpui::test]
fn a_failed_watch_stays_noticed_until_reconnect_installs_a_new_watcher(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");

    // A watcher that cannot start records persistent health, not a transient error.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.watch = never_starts;
            app.reconnect_watcher(cx);
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("watch-inactive-notice").is_some());
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.watch_failure.is_some());
        assert!(app.watcher.is_none());
        assert!(app.error.is_none());
    });

    // A manual refresh reloads the graph but does not make the watcher look healthy.
    std::fs::write(page_path(&graph), "- DOING beta\n").unwrap();
    window.update(|_, cx| view.update(cx, |app, cx| app.update_graph(None, cx)));
    window.run_until_parked();
    assert!(ids_by_title(&mut window, &view).contains_key("beta"));
    assert!(window.debug_bounds("watch-inactive-notice").is_some());
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.watch_failure.is_some());
        assert!(app.error.is_none());
    });

    // The notice's own action starts a new watcher and reloads the graph in full.
    std::fs::write(page_path(&graph), "- DOING gamma\n").unwrap();
    window.update(|_, cx| view.update(cx, |app, _| app.watch = starters::starts));
    let reconnect = window
        .debug_bounds("watch-reconnect")
        .expect("the notice offers a reconnect action");
    window.simulate_click(reconnect.center(), gpui::Modifiers::default());
    window.run_until_parked();
    assert!(ids_by_title(&mut window, &view).contains_key("gamma"));
    assert!(window.debug_bounds("watch-inactive-notice").is_none());
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.watch_failure.is_none());
        assert!(
            app.watcher.is_some(),
            "reconnect must install a new watcher"
        );
    });
}

#[gpui::test]
fn a_reconnect_result_is_installed_only_for_the_graph_still_open(cx: &mut gpui::TestAppContext) {
    let (previous, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher(
                graph_root(&previous),
                Err(notify::Error::generic("watcher unavailable in this test")),
                cx,
            );
            cx.notify();
        });
    });
    window.run_until_parked();
    let stale = window.update(|_, cx| {
        let app = view.read(cx);
        (app.graph_generation, graph_root(&previous))
    });

    // The reader switches graphs before the reconnect's watcher start finishes.
    let next_source = "- DOING switched\n";
    let (next, mut store) = graph(next_source);
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.graph_generation += 1;
            app.store = Some(store);
            app.tasks = tasks;
            app.root = Some(next.path().join("graph"));
            cx.notify();
        });
    });
    window.run_until_parked();

    // The slow start returns a watcher for the previous graph. The graph that is open now is not
    // the one it was started for, so it is dropped rather than installed over the new one.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher_if_current(
                stale.0,
                stale.1.clone(),
                starters::starts(&stale.1),
                cx,
            );
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.watcher.is_none(),
            "a watcher for the previous graph was installed after switching"
        );
        assert!(app.error.is_none());
        assert_eq!(app.root, Some(next.path().join("graph")));
    });
    assert!(ids_by_title(&mut window, &view).contains_key("switched"));
    assert_eq!(
        std::fs::read_to_string(page_path(&previous)).unwrap(),
        "- DOING alpha\n"
    );

    // A start that was issued for the graph that is still open installs its watcher and clears
    // the failure recorded for it.
    let current = window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.watch_failure = Some("watcher not connected".to_owned());
            (app.graph_generation, app.root.clone().unwrap())
        })
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher_if_current(
                current.0,
                current.1.clone(),
                starters::starts(&current.1),
                cx,
            );
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.watcher.is_some(), "the current graph is watched again");
        assert!(app.watch_failure.is_none());
    });
}

#[gpui::test]
fn reconnect_click_does_not_run_the_watcher_starter_on_the_ui_thread(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");

    // Start from a failed watcher and route the next start through the recording starter.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher(
                graph_root(&graph),
                Err(notify::Error::generic("watcher unavailable in this test")),
                cx,
            );
            app.watch = recording;
            cx.notify();
        });
    });
    window.run_until_parked();
    let _ = entered();

    // The click only queues the start: the UI thread is not held in the starter.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.reconnect_watcher(cx);
        });
    });
    assert!(
        !entered(),
        "reconnect ran the watcher starter inline on the UI thread"
    );
    window.run_until_parked();
    assert!(entered(), "the queued starter never ran");
    window.update(|_, cx| assert!(view.read(cx).watcher.is_some()));
}

#[gpui::test]
fn refreshing_from_the_error_banner_does_not_clear_the_watcher_notice(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher(
                graph_root(&graph),
                Err(notify::Error::generic("watcher unavailable in this test")),
                cx,
            );
            app.error = Some("Could not refresh tasks: disk full".to_owned());
            cx.notify();
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("watch-inactive-notice").is_some());

    let refresh = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"error-refresh".into())
            .expect("the error banner offers a refresh")
            .bounds()
            .center()
    });
    window.simulate_click(refresh, gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.error.is_none(), "the transient error was cleared");
        assert!(app.watch_failure.is_some(), "the watcher is still down");
    });
    assert!(
        window.debug_bounds("watch-inactive-notice").is_some(),
        "a manual refresh made a broken watcher look healthy"
    );
}

#[gpui::test]
fn the_settings_rescan_keeps_the_watcher_notice_while_the_graph_reloads(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.install_watcher(
                graph_root(&graph),
                Err(notify::Error::generic("watcher unavailable in this test")),
                cx,
            );
            cx.notify();
        });
    });
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    assert!(window.debug_bounds("watch-inactive-notice").is_some());

    std::fs::write(page_path(&graph), "- DOING beta\n").unwrap();
    let rescan = window
        .debug_bounds("settings-rescan-graph")
        .expect("the settings graph band offers a rescan");
    window.simulate_click(rescan.center(), gpui::Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.watch_failure.is_some());
        assert!(app.error.is_none());
    });
    assert!(window.debug_bounds("watch-inactive-notice").is_some());

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.close_surface(window, cx));
    });
    window.run_until_parked();
    assert!(ids_by_title(&mut window, &view).contains_key("beta"));
    assert!(window.debug_bounds("watch-inactive-notice").is_some());
}

#[gpui::test]
fn unreadable_file_refresh_shows_a_notice_without_losing_healthy_tasks(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Healthy\n");
    let relative = std::path::PathBuf::from("pages/Bad.md");
    let path = graph_root(&graph).join(&relative);
    std::fs::write(&path, [0xff]).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.refresh(
                watch::FileChanges {
                    full: false,
                    paths: [relative.clone()].into_iter().collect(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("skipped-pages-notice").is_some());
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.skipped_pages, std::slice::from_ref(&relative));
        assert!(app.error.is_none());
        assert_eq!(app.tasks[0].title, "Healthy");
    });

    std::fs::write(path, "- DOING Recovered\n").unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.refresh(
                watch::FileChanges {
                    full: false,
                    paths: [relative].into_iter().collect(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("skipped-pages-notice").is_none());
    assert!(ids_by_title(&mut window, &view).contains_key("Recovered"));
}

#[gpui::test]
fn continuous_file_events_cannot_postpone_a_refresh(cx: &mut gpui::TestAppContext) {
    let executor = cx.executor();
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let path = page_path(&graph);
    let root = graph.path().join("graph");
    let (send, events) = async_channel::unbounded();
    let _listener = window.update(|_, cx| view.update(cx, |_, cx| watch::listen(root, events, cx)));
    std::fs::write(&path, durable_page("updated alpha")).unwrap();
    for _ in 0..7 {
        send.try_send(Ok(
            Event::new(EventKind::Modify(ModifyKind::Any)).add_path(path.clone())
        ))
        .unwrap();
        executor.advance_clock(Duration::from_millis(40));
    }
    window.run_until_parked();
    assert!(ids_by_title(&mut window, &view).contains_key("updated alpha"));
}
