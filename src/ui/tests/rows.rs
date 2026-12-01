//! The completed section: its rows keep their content height at the bottom of the list.

use std::collections::HashSet;

use super::*;

#[gpui::test]
fn expanded_completed_rows_keep_their_content_height_at_the_bottom(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, ListOffset, point, px, size};

    let graph = tempfile::tempdir().unwrap();
    let pages = graph.path().join("pages");
    std::fs::create_dir(&pages).unwrap();
    let source = (0..200)
        .map(|index| {
            let title = if index == 20 {
                "aspen rasa service".to_owned()
            } else {
                format!("completed {index}")
            };
            format!(
                "- DONE {title}\n  SCHEDULED: <2021-10-21 Thu>\n  :LOGBOOK:\n  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 10:00]\n  :END:\n"
            )
        })
        .collect::<String>();
    std::fs::write(pages.join("Completed.md"), source).unwrap();
    let mut store = TaskStore::open(graph.path()).unwrap();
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
            app.show_completed = false;
            app
        })
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_completed(cx));
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    let ids = window.update(|_, cx| {
        let app = view.read(cx);
        app.entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .map(|index| app.tasks[index].id().clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 200);
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids[0].clone())
    );
    window.simulate_keystrokes("j");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids[1].clone())
    );
    window.simulate_keystrokes("k");
    assert_eq!(
        window.update(|_, cx| view.read(cx).selected.clone()),
        Some(ids[0].clone())
    );
    let count = window.update(|_, cx| view.read(cx).list.item_count());
    window.update(|_, cx| {
        view.read(cx).list.scroll_to(ListOffset {
            item_ix: count,
            offset_in_item: px(0.),
        });
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    let heights = window.update(|_, cx| {
        let list = &view.read(cx).list;
        (1..count)
            .filter_map(|index| list.bounds_for_item(index))
            .map(|bounds| bounds.size.height)
            .collect::<Vec<_>>()
    });
    assert!(!heights.is_empty());
    assert!(
        heights.iter().all(|height| *height <= px(200.)),
        "unexpected completed row heights: {heights:?}"
    );

    let selected = window.update(|window, cx| {
        let (index, id) = {
            let app = view.read(cx);
            let index = app
                .entries
                .iter()
                .rev()
                .find_map(|entry| entry.task_index())
                .unwrap();
            (index, app.tasks[index].id().clone())
        };
        view.update(cx, |app, cx| {
            app.selected = Some(id.clone());
            app.show_editor(index, window, cx);
        });
        id
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    let heights = window.update(|_, cx| {
        let app = view.read(cx);
        (1..count)
            .filter_map(|index| app.list.bounds_for_item(index))
            .map(|bounds| bounds.size.height)
            .collect::<Vec<_>>()
    });
    assert_eq!(
        window.update(|_, cx| view
            .read(cx)
            .editor
            .as_ref()
            .map(|editor| editor.task.clone())),
        Some(selected.clone())
    );
    assert!(
        heights.iter().all(|height| *height <= px(200.)),
        "selected completed row heights: {heights:?}"
    );

    let tasks = window.update(|_, cx| view.read(cx).tasks.clone());
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.apply_external(tasks, today, cx));
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone()
    });
    let heights = window.update(|_, cx| {
        let list = &view.read(cx).list;
        (1..count)
            .filter_map(|index| list.bounds_for_item(index))
            .map(|bounds| bounds.size.height)
            .collect::<Vec<_>>()
    });
    assert!(
        heights.iter().all(|height| *height <= px(200.)),
        "completed row heights after external refresh: {heights:?}"
    );
}
