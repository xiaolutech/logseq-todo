use std::time::Duration;

use notify::{Event, EventKind, event::ModifyKind};

use super::*;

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
