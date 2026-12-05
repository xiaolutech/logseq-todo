use std::time::Duration;

use notify::{Event, EventKind, event::ModifyKind};

use super::*;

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
