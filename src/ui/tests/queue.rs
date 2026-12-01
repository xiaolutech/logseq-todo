//! The work queue: edits and refreshes issued while other work is in flight.

use super::*;

#[gpui::test]
fn back_to_back_edits_both_take_effect(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let alpha = app.task_index(&ids["alpha"]).unwrap();
            let beta = app.task_index(&ids["beta"]).unwrap();
            app.update_graph(Some((alpha, Change::Complete)), cx);
            // The first edit owns the store now; the second used to be dropped on the floor.
            app.update_graph(Some((beta, Change::Complete)), cx);
            assert!(app.busy());
            assert!(app.in_flight);
            assert_eq!(app.pending.len(), 1);
        });
    });
    window.run_until_parked();
    let statuses = window.update(|_, cx| {
        let app = view.read(cx);
        assert!(!app.in_flight);
        assert!(app.pending.is_empty());
        app.tasks
            .iter()
            .map(|task| (task.title.clone(), task.status))
            .collect::<HashMap<_, _>>()
    });
    assert_eq!(statuses["alpha"], TaskMarker::Done);
    assert_eq!(statuses["beta"], TaskMarker::Done);
    let page = std::fs::read_to_string(graph.path().join("pages/Tasks.md")).unwrap();
    assert!(
        page.contains("DONE alpha"),
        "page did not keep the first edit: {page}"
    );
    assert!(
        page.contains("DONE beta"),
        "page did not keep the second edit: {page}"
    );
}

#[gpui::test]
fn an_edit_issued_during_a_refresh_still_lands(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let alpha = app.task_index(&ids["alpha"]).unwrap();
            // A full reload from disk is in flight; the user's completion must still be queued.
            app.update_graph(None, cx);
            app.update_graph(Some((alpha, Change::Complete)), cx);
            assert!(app.busy());
            assert!(app.in_flight);
            assert_eq!(app.pending.len(), 1);
        });
    });
    window.run_until_parked();
    let (status, error) = window.update(|_, cx| {
        let app = view.read(cx);
        let status = app
            .tasks
            .iter()
            .find(|task| task.title == "alpha")
            .map(|task| task.status);
        assert!(!app.in_flight);
        assert!(app.pending.is_empty());
        (status, app.error.clone())
    });
    assert_eq!(status, Some(TaskMarker::Done));
    assert_eq!(error, None);
    let page = std::fs::read_to_string(graph.path().join("pages/Tasks.md")).unwrap();
    assert!(
        page.contains("DONE alpha"),
        "page did not keep the edit made during the refresh: {page}"
    );
}

#[gpui::test]
fn selection_survives_a_refresh_that_reorders_tasks(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
    refresh(graph.path(), &reordered_page(), &view, window);
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
    // j/k continue from the selected task's new row: gamma, alpha, beta.
    window.simulate_keystrokes("k");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["alpha"].clone())
    );
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids["beta"].clone())
    );
}
