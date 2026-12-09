//! Which views list finished work: a completion belongs to a day, not to an open-ended range.

use gpui::{point, size};

use super::*;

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
    let draw = |window: &mut gpui::VisualTestContext| {
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone().into_element()
        });
    };
    // The rows a view draws, the rows under its completed header, and that header's count.
    let shown = |window: &mut gpui::VisualTestContext| {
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
    };
    draw(&mut window);
    // Today logs the day itself, so the task finished today is under its completed header.
    assert_eq!(
        shown(&mut window),
        (Vec::<String>::new(), vec!["finished today".to_owned()], 1)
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
        // Someday spans every day past the next two weeks, so it keeps no finished work either.
        (View::Someday, Vec::new(), Vec::new(), 0),
    ];
    for (kind, rows, finished, count) in expected {
        window.update(|window, cx| view.update(cx, |app, cx| app.switch_view(kind, window, cx)));
        draw(&mut window);
        assert_eq!(shown(&mut window), (rows, finished, count), "{kind:?}");
    }
    // The sidebar count and the list agree: the badge counts the work that is left, and nothing
    // in this view is finished.
    window.update(|_, cx| assert_eq!(view.read(cx).view_count(View::Overdue), 1));
}
