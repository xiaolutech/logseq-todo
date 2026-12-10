use std::{cell::Cell, rc::Rc, time::Duration};

use chrono::{DateTime, Local, TimeZone};
use gpui::AppContext as _;
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::presentation::Group;
use logseq_todo::tasks::{Change, deadline_soon};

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
        "- TODO becomes due soon\n  DEADLINE: <2026-07-17 Fri>\n",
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
    assert_eq!(before_counts, [2, 0, 3, 1]);
    window.run_until_parked();
    now.set(after);
    executor.advance_clock(Duration::from_secs(1));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.today, after.date_naive());
        assert_eq!(counts().map(|kind| app.view_count(kind)), [3, 1, 3, 0]);
        assert_eq!(
            app.groups()
                .into_iter()
                .map(|(group, tasks)| (group, app.tasks[tasks[0]].title.as_str()))
                .collect::<Vec<_>>(),
            [
                (Group::Overdue, "overdue"),
                (Group::DueSoon, "becomes due soon"),
                (Group::Today, "becomes today"),
            ]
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

#[gpui::test]
fn completing_overdue_work_in_today_only_lists_it_on_the_completion_day(
    cx: &mut gpui::TestAppContext,
) {
    let clock = Rc::new(Cell::new(Local::now()));
    let now = clock.clone();
    let (graph, mut store) = graph("- TODO overdue\n  SCHEDULED: <2021-10-22 Fri>\n");
    let root = graph_root(&graph);
    let tasks = store.list(clock.get().date_naive(), false).unwrap();
    cx.update(gpui_component::init);
    let mut view = None;
    let (_, mut window) = window_view(cx, |window, cx| {
        let app = cx.new(|cx| {
            let mut app = TodoApp::with_clock(Locale::resolve(None), move || now.get(), window, cx);
            app.store = Some(store);
            app.root = Some(root);
            app.tasks = tasks;
            app
        });
        view = Some(app.clone());
        gpui_component::Root::new(app, window, cx)
    });
    let view = view.unwrap();
    let executor = cx.executor().clone();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert_eq!(app.groups(), [(Group::Overdue, vec![0])]);
            app.update_graph(Some((0, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();
    let completed = window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[0].status, TaskMarker::Done);
        DateTime::from_timestamp_micros(app.activity.time(&app.tasks[0]).unwrap())
            .unwrap()
            .with_timezone(&Local)
    });
    clock.set(completed);
    executor.advance_clock(Duration::from_secs(60));
    window.run_until_parked();
    window.update(|_, cx| assert_eq!(view.read(cx).completed_indices().next(), Some(0)));

    let tomorrow = completed.date_naive().succ_opt().unwrap();
    clock.set(
        tomorrow
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .unwrap(),
    );
    executor.advance_clock(Duration::from_secs(60));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.today, tomorrow);
        assert_eq!(app.completed_indices().next(), None);
    });
}
