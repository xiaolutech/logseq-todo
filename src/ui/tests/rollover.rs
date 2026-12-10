use std::{cell::Cell, rc::Rc, time::Duration};

use chrono::{Local, TimeZone};
use gpui::AppContext as _;
use logseq_graph::domain::PlanningKind;
use logseq_todo::presentation::Group;
use logseq_todo::tasks::deadline_soon;

use super::*;

#[gpui::test]
fn local_midnight_moves_tasks_between_views_without_reopening_graph(cx: &mut gpui::TestAppContext) {
    let before = Local.with_ymd_and_hms(2026, 7, 14, 23, 59, 59).unwrap();
    let after = Local.with_ymd_and_hms(2026, 7, 15, 0, 0, 0).unwrap();
    let now = Rc::new(Cell::new(before));
    let clock = now.clone();
    let (_graph, mut store) = graph(concat!(
        "- TODO overdue\n  SCHEDULED: <2026-07-14 Tue>\n",
        "- TODO becomes today\n  SCHEDULED: <2026-07-15 Wed>\n",
        "- TODO becomes urgent\n  DEADLINE: <2026-07-18 Sat>\n",
        "- TODO enters upcoming\n  SCHEDULED: <2026-07-29 Wed>\n",
    ));
    let tasks = store.list(before.date_naive(), false).unwrap();
    let root = graph_root(&_graph);
    cx.update(gpui_component::init);
    let executor = cx.executor().clone();
    let mut window = empty_window(cx);
    let view = window.update(|window, cx| {
        cx.new(|cx| {
            let mut app =
                TodoApp::with_clock(Locale::resolve(None), move || clock.get(), window, cx);
            app.store = Some(store);
            app.root = Some(root);
            app.tasks = tasks;
            app
        })
    });
    let counts = || [View::Today, View::Overdue, View::Upcoming, View::Someday];
    let before_counts = window.update(|_, cx| counts().map(|kind| view.read(cx).view_count(kind)));
    assert_eq!(before_counts, [1, 0, 2, 1]);
    window.run_until_parked();
    now.set(after);
    executor.advance_clock(Duration::from_secs(1));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.today, after.date_naive());
        assert_eq!(counts().map(|kind| app.view_count(kind)), [2, 1, 2, 0]);
        assert_eq!(
            app.groups()
                .into_iter()
                .map(|(group, tasks)| (group, app.tasks[tasks[0]].title.as_str()))
                .collect::<Vec<_>>(),
            [(Group::Overdue, "overdue"), (Group::Today, "becomes today")]
        );
        let due = app
            .tasks
            .iter()
            .find(|task| task.title == "becomes urgent")
            .unwrap();
        let deadline = due.date(PlanningKind::Deadline).unwrap();
        assert!(!deadline_soon(deadline, before.date_naive()));
        assert!(deadline_soon(deadline, app.today));
    });
}
