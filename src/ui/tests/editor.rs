//! The editor: staying bound to its task and keeping an unsaved draft across a refresh.

use super::*;

#[gpui::test]
fn the_editor_stays_bound_to_its_task_across_a_refresh(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(window, &view);
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    assert_eq!(
        window.update(|_, cx| view
            .read(cx)
            .editor
            .as_ref()
            .map(|editor| editor.task.clone())),
        Some(ids["alpha"].clone())
    );
    refresh(graph.path(), &reordered_page(), &view, window);
    let editing = window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref()?;
        let index = app.task_index(&editor.task)?;
        Some((app.tasks[index].title.clone(), editor.task.clone()))
    });
    assert_eq!(editing, Some(("alpha".to_owned(), ids["alpha"].clone())));
}

#[gpui::test]
fn an_external_title_change_keeps_the_unsaved_draft(cx: &mut gpui::TestAppContext) {
    let (graph, view, window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor
                .input
                .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
        });
    });
    refresh(
        graph.path(),
        &durable_page("alpha rewritten"),
        &view,
        window,
    );
    assert_eq!(
        window.update(|_, cx| view.read(cx).external_draft.clone()),
        Some("unsaved draft".to_owned())
    );
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
}
