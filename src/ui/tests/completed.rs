//! Which views list finished work: a completion belongs to a day, not to an open-ended range.

use gpui::{point, size};

use super::*;

/// Draws the app, which is what rebuilds the rows a view shows.
fn draw(view: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
}

/// The rows a view shows, the rows under its completed header, and that header's count.
fn shown(
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
) -> (Vec<String>, Vec<String>, usize) {
    window.update(|_, cx| {
        let app = view.read(cx);
        let (mut rows, mut finished, mut count) = (Vec::new(), Vec::new(), 0);
        let mut in_completed = false;
        for entry in &app.entries {
            match *entry {
                appearance::Entry::Completed(shown) => {
                    count = shown;
                    in_completed = true;
                }
                appearance::Entry::Task { index } => {
                    let title = app.tasks[index].title.clone();
                    if in_completed {
                        finished.push(title);
                    } else {
                        rows.push(title);
                    }
                }
                _ => {}
            }
        }
        (rows, finished, count)
    })
}

#[gpui::test]
fn only_views_that_pin_a_day_list_finished_work(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_graph(
        cx,
        concat!(
            "- DONE finished long ago\n",
            "  SCHEDULED: <2021-10-21 Thu>\n",
            "- TODO still owed\n",
            "  SCHEDULED: <2021-10-22 Fri>\n",
            "- DONE finished today\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
            "  :LOGBOOK:\n",
            "  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 09:00]\n",
            "  :END:\n",
            "- DONE finished ahead\n",
            "  SCHEDULED: <2026-12-10 Thu>\n",
            "- DONE planned far out\n",
            "  SCHEDULED: <2027-03-01 Mon>\n",
        ),
    );
    draw(&view, &mut window);
    // Today logs the day itself, so the task finished today is under its completed header.
    assert_eq!(
        shown(&view, &mut window),
        (
            vec!["still owed".to_owned()],
            vec!["finished today".to_owned()],
            1
        )
    );
    let expected = [
        // Overdue keeps the work that is left: finished work is not waiting there any more.
        (View::Overdue, vec!["still owed".to_owned()], Vec::new(), 0),
        // Upcoming pins a day per group, so work finished ahead of its day stays with that day.
        (
            View::Upcoming,
            Vec::new(),
            vec!["finished ahead".to_owned()],
            1,
        ),
        // Someday spans every day past the Upcoming window, so it keeps no finished work either.
        (View::Someday, Vec::new(), Vec::new(), 0),
    ];
    for (kind, rows, finished, count) in expected {
        window.update(|window, cx| view.update(cx, |app, cx| app.switch_view(kind, window, cx)));
        draw(&view, &mut window);
        assert_eq!(
            shown(&view, &mut window),
            (rows, finished, count),
            "{kind:?}"
        );
    }
    // The sidebar count and the list agree: the badge counts the work that is left, and nothing
    // in this view is finished.
    window.update(|_, cx| assert_eq!(view.read(cx).view_count(View::Overdue), 1));
}

#[gpui::test]
fn completed_groups_done_and_canceled_by_activity_and_anytime_keeps_waiting(
    cx: &mut gpui::TestAppContext,
) {
    let (_graph, view, mut window) = open_graph(
        cx,
        concat!(
            "- DONE finished\n",
            "  :LOGBOOK:\n",
            "  * State \"DONE\" from \"TODO\" [2026-11-29 Sun 09:00]\n",
            "  :END:\n",
            "- CANCELED dropped\n",
            "  :LOGBOOK:\n",
            "  CLOCK: [2026-11-30 Mon 08:00]--[2026-11-30 Mon 09:00] => 01:00\n",
            "  :END:\n",
            "- CANCELLED also dropped\n",
            "- WAITING blocked\n",
            "- WAITING planned\n",
            "  SCHEDULED: <2026-12-04 Fri>\n",
        ),
    );
    window.simulate_keystrokes("5");
    draw(&view, &mut window);
    assert_eq!(
        shown(&view, &mut window),
        (
            vec![
                "dropped".to_owned(),
                "finished".to_owned(),
                "also dropped".to_owned()
            ],
            Vec::new(),
            0,
        ),
    );
    window.update(|_, cx| {
        assert!(
            view.read(cx)
                .entries
                .iter()
                .any(|entry| matches!(entry, appearance::Entry::Activity { known: true, .. }))
        );
    });
    window.simulate_keystrokes("3");
    draw(&view, &mut window);
    assert_eq!(
        shown(&view, &mut window),
        (vec!["blocked".to_owned()], Vec::new(), 0),
    );
}

#[gpui::test]
fn finishing_a_task_in_overdue_keeps_its_row_only_while_it_leaves(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;
    use logseq_todo::tasks::Change;

    // The undo toast is a deferred layer, so this test runs the rooted window the app runs and
    // lets it draw itself instead of drawing the task list on its own.
    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- TODO still owed\n  SCHEDULED: <2021-10-22 Fri>\n");
    let executor = cx.executor().clone();
    window
        .update(|window, cx| view.update(cx, |app, cx| app.switch_view(View::Overdue, window, cx)));
    // A keystroke draws the next frame; the row it does not touch is what the view lists.
    window.simulate_keystrokes("j");
    assert_eq!(
        shown(&view, &mut window),
        (vec!["still owed".to_owned()], Vec::new(), 0)
    );
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let index = app
                .tasks
                .iter()
                .position(|task| task.title == "still owed")
                .unwrap();
            app.update_graph(Some((index, Change::Status(TaskMarker::Done))), cx);
        })
    });
    window.simulate_keystrokes("j");
    // The row holds its place while it leaves, so the pointer is not left over another task, and
    // it is not filed as finished work in the view either.
    window.update(|_, cx| {
        assert!(view.read(cx).motions.iter().any(|motion| motion.leaving));
    });
    assert_eq!(
        shown(&view, &mut window),
        (vec!["still owed".to_owned()], Vec::new(), 0)
    );
    executor.advance_clock(std::time::Duration::from_millis(2000));
    window.simulate_keystrokes("j");
    assert_eq!(
        shown(&view, &mut window),
        (Vec::<String>::new(), Vec::new(), 0)
    );
}

#[gpui::test]
fn completing_a_row_leaves_other_rows_editable_while_it_leaves(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;
    use logseq_todo::tasks::Change;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- TODO first\n  SCHEDULED: <2021-10-22 Fri>\n- TODO second\n  SCHEDULED: <2021-10-22 Fri>\n",
    );
    let executor = cx.executor().clone();
    window
        .update(|window, cx| view.update(cx, |app, cx| app.switch_view(View::Overdue, window, cx)));
    window.simulate_keystrokes("j");

    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let first = app.tasks.iter().position(|t| t.title == "first").unwrap();
            app.update_graph(Some((first, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = view.read(cx);
        let first = app.tasks.iter().find(|t| t.title == "first").unwrap();
        let second = app.tasks.iter().find(|t| t.title == "second").unwrap();
        assert!(!app.row_editable(first));
        assert!(app.row_editable(second));
    });

    executor.advance_clock(std::time::Duration::from_millis(500));
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let second = app.tasks.iter().position(|t| t.title == "second").unwrap();
            app.update_graph(Some((second, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();

    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.motions.len(), 2);
        assert!(app.motions.iter().all(|motion| motion.leaving));
    });

    // After 1400ms more (1900ms total), the first row has finished leaving while the second stays.
    executor.advance_clock(std::time::Duration::from_millis(1400));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.motions.len(), 1);
        assert_eq!(app.motions[0].before.title, "second");
    });

    executor.advance_clock(std::time::Duration::from_millis(600));
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).motions.is_empty()));
}
