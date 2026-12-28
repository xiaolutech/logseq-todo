//! The completed section: its rows keep their content height at the bottom of the list.

use std::collections::HashSet;

use gpui::IntoElement as _;

use super::*;
use crate::ui::components::task::RepeatEditorAction;
use logseq_graph::domain::PlanningKind;
use logseq_todo::tasks::{Cadence, Repeat, RepeatUnit};

#[gpui::test]
fn anytime_uses_spacing_and_labels_to_group_tasks_by_page(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (graph, view, mut window) =
        open_graph_sized(cx, "- TODO First\n- TODO Second\n", 1120., 740.);
    let pages = graph_root(&graph).join("pages");
    std::fs::write(pages.join("Studio.md"), "- TODO Third\n").unwrap();
    std::fs::write(pages.join("Workshop.md"), "- TODO Fourth\n").unwrap();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let tasks = app.store.as_mut().unwrap().list(app.today, true).unwrap();
            app.apply_external(tasks, cx);
            app.switch_view(View::Anytime, window, cx);
        });
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });

    let row_selectors = window.update(|_, cx| {
        let selectors = ["task-row-0", "task-row-1", "task-row-2", "task-row-3"];
        ["First", "Second", "Third", "Fourth"].map(|title| {
            let index = view
                .read(cx)
                .tasks
                .iter()
                .position(|task| task.title == title)
                .unwrap();
            selectors[index]
        })
    });
    let [first, second, third, fourth] =
        row_selectors.map(|selector| window.debug_bounds(selector).unwrap());
    let within_page = second.top() - first.bottom();
    assert!(within_page >= px(0.));
    let mut sections = [
        (
            "task-section-Tasks",
            "task-section-label-Tasks",
            first,
            second,
        ),
        (
            "task-section-Studio",
            "task-section-label-Studio",
            third,
            third,
        ),
        (
            "task-section-Workshop",
            "task-section-label-Workshop",
            fourth,
            fourth,
        ),
    ]
    .map(|(section_selector, label_selector, first, last)| {
        let section = window.debug_bounds(section_selector).unwrap();
        let label = window.debug_bounds(label_selector).unwrap();
        assert_eq!(
            label.left() - first.left(),
            px(12.),
            "{label_selector}: label inset"
        );
        assert!(
            label.top() >= section.top() && label.bottom() <= first.top(),
            "{label_selector}: label above its rows"
        );
        assert_eq!(
            section.bottom(),
            first.top(),
            "{section_selector}: header sits directly above its first row"
        );
        (section.top(), last.bottom())
    });
    sections.sort_by_key(|(top, _)| *top);
    for pair in sections.windows(2) {
        let between_pages = pair[1].0 - pair[0].1;
        assert_eq!(between_pages, px(16.));
        assert!(between_pages > within_page);
    }
}

#[gpui::test]
fn switching_lists_resets_local_note_disclosure(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;
    use logseq_graph::domain::TaskMarker;

    let source = "- DOING Parent\n  - Note\n    - Nested note\n";
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    assert!(window.debug_bounds("task-children").is_some());
    let toggle = window.debug_bounds("toggle-subtasks").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("task-children").is_none());
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Status(TaskMarker::Doing), window, cx)
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("task-children").is_some());
    window.update(|_, cx| assert!(view.read(cx).list_expansion.is_empty()));
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
}

#[gpui::test]
fn returning_from_a_hidden_subtask_keeps_the_list_selection(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;
    use logseq_graph::domain::TaskMarker;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING Unrelated\n- DOING Parent\n  - DOING Child\n");
    let toggle = window.debug_bounds("toggle-subtasks").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    let open = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"open-task".into())
            .last()
            .unwrap()
            .bounds()
    });
    window.simulate_click(open.center(), Modifiers::default());
    window.run_until_parked();
    let open = window.debug_bounds("open-task").unwrap();
    window.simulate_click(open.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.tasks[app.task_index(&app.editor.as_ref().unwrap().task).unwrap()].title,
            "Child"
        );
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let selected = app.task_index(app.selected.as_ref().unwrap()).unwrap();
        assert_eq!(app.tasks[selected].title, "Parent");
        assert_eq!(
            app.list_expansion.get(app.tasks[selected].id()),
            Some(&false)
        );
    });
    window.simulate_keystrokes("x");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        for task in &app.tasks {
            assert_eq!(
                task.status,
                if task.title == "Parent" {
                    TaskMarker::Done
                } else {
                    TaskMarker::Doing
                }
            );
        }
    });
}

#[gpui::test]
fn subtasks_collapse_without_opening_zoom_and_search_reveals_matches(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - DOING Child\n    - DOING Grandchild\n- DOING Other\n",
    );
    let titles = |app: &TodoApp| {
        app.entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .map(|index| app.tasks[index].title.clone())
            .collect::<Vec<_>>()
    };
    window.update(|_, cx| assert_eq!(titles(view.read(cx)), ["Parent", "Child", "Other"]));
    let source = std::fs::read_to_string(page_path(&_graph)).unwrap();
    let child_toggle = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"toggle-subtasks".into())[1].bounds()
    });
    window.simulate_click(child_toggle.center(), Modifiers::default());
    window.run_until_parked();
    let toggle = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"toggle-subtasks".into())[0].bounds()
    });
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none(), "expanding is not a Zoom action");
        assert_eq!(titles(app), ["Parent", "Other"]);
    });
    let toggle = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"toggle-subtasks".into())[0].bounds()
    });
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            titles(view.read(cx)),
            ["Parent", "Child", "Grandchild", "Other"]
        )
    });

    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| view.update(cx, |app, cx| app.set_search("Child", cx)));
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.list_expansion.is_empty());
        assert_eq!(titles(app), ["Child", "Grandchild"]);
    });
    assert_eq!(std::fs::read_to_string(page_path(&_graph)).unwrap(), source);
}

#[gpui::test]
fn hierarchical_rows_indent_and_enter_opens_the_selected_subtask(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - DOING Child\n    - DOING Grandchild\n",
    );
    window.simulate_resize(size(px(860.), px(550.)));
    window.run_until_parked();
    let child_toggle = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"toggle-subtasks".into())[1].bounds()
    });
    window.simulate_click(child_toggle.center(), gpui::Modifiers::default());
    window.run_until_parked();
    let rows = ["task-row-0", "task-row-1", "task-row-2"];
    let bounds = rows.map(|row| window.debug_bounds(row).unwrap());
    assert!(bounds[0].left() < bounds[1].left());
    assert!(bounds[1].left() < bounds[2].left());
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let task = &app.editor.as_ref().unwrap().task;
        assert_eq!(app.tasks[app.task_index(task).unwrap()].title, "Child");
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none());
        assert_eq!(
            app.entries
                .iter()
                .filter_map(|entry| entry.task_index())
                .count(),
            3
        );
    });
}

#[gpui::test]
fn wide_row_metadata_opens_the_task(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, size};

    let (_tmp, view, mut window) = open_graph(
        cx,
        "- DOING Review the launch brief\n  SCHEDULED: <2030-01-02 Wed>\n",
    );
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    let metadata = window.debug_bounds("task-metadata").unwrap();
    window.simulate_click(metadata.center(), Modifiers::default());
    window.update(|_, cx| assert!(view.read(cx).editor.is_some()));
}

#[gpui::test]
fn wide_rows_place_metadata_below_the_title(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, _view, mut window) = open_graph(
        cx,
        "- DOING Review the launch brief\n  SCHEDULED: <2030-01-02 Wed>\n",
    );
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        _view.clone().into_element()
    });
    let title = window.debug_bounds("task-title").unwrap();
    let metadata = window.debug_bounds("task-metadata").unwrap();
    assert!(
        metadata.top() >= title.bottom(),
        "metadata is a second line, not a right column: {title:?} -> {metadata:?}"
    );
    assert!(
        (metadata.left() - title.left()).abs() <= px(1.),
        "metadata starts on the title's left edge: {title:?} -> {metadata:?}"
    );
}

#[gpui::test]
fn calendar_has_its_own_shortcut_and_numbers_follow_the_sidebar(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) =
        open_graph(cx, include_str!("../../../fixtures/demo/pages/Studio.md"));
    for (keys, kind) in [
        ("1", View::Today),
        ("2", View::Upcoming),
        ("3", View::Anytime),
        ("4", View::Someday),
        ("5", View::Completed),
        ("6 7 8 9 0", View::Completed),
    ] {
        window.simulate_keystrokes(keys);
        window.update(|_, cx| assert_eq!(view.read(cx).view, kind));
    }
    window.simulate_keystrokes("c");
    window.update(|_, cx| {
        assert_eq!(view.read(cx).view, View::Calendar);
    });
}

#[gpui::test]
fn calendar_week_renders_its_columns_and_remembers_the_mode(cx: &mut gpui::TestAppContext) {
    use gpui::size;
    use logseq_todo::presentation::CalendarMode;

    let (_tmp, view, mut window) = open_graph(
        cx,
        concat!(
            "- TODO Before #before\n  SCHEDULED: <2026-11-29 Sun>\n",
            "- TODO Monday #monday\n  SCHEDULED: <2026-11-30 Mon>\n",
            "- TODO Sunday #sunday\n  DEADLINE: <2026-12-06 Sun>\n",
            "- TODO After #after\n  SCHEDULED: <2026-12-07 Mon>\n",
        ),
    );
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.root = Some(app.store.as_ref().unwrap().root().to_owned())
        });
    });
    window.simulate_resize(size(px(1120.), px(550.)));
    window.simulate_keystrokes("c");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.switch_calendar_mode(CalendarMode::Week, cx)
        });
    });
    assert!(
        window
            .debug_bounds("calendar-week-day-2026-11-30")
            .is_some()
    );
    assert!(
        window
            .debug_bounds("calendar-week-day-2026-12-06")
            .is_some()
    );
    assert!(
        window
            .debug_bounds("calendar-week-day-2026-12-07")
            .is_none()
    );

    window.simulate_keystrokes("1 c");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.calendar_mode == CalendarMode::Week);
        assert_eq!(app.view, View::Calendar);
    });
}

#[gpui::test]
fn calendar_month_week_round_trip_preserves_the_anchor_at_a_year_boundary(
    cx: &mut gpui::TestAppContext,
) {
    use chrono::NaiveDate;
    use logseq_todo::presentation::{CalendarMode, calendar_week};

    let (_tmp, view, mut window) = open_graph(cx, "");
    let january = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    window.simulate_keystrokes("c");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.show_calendar_date(january, cx);
            app.switch_calendar_mode(CalendarMode::Week, cx);
            let week = calendar_week(app.calendar_anchor);
            assert_eq!(week[0], NaiveDate::from_ymd_opt(2026, 12, 28));
            assert_eq!(week[6], NaiveDate::from_ymd_opt(2027, 1, 3));
            app.switch_calendar_mode(CalendarMode::Month, cx);
            assert_eq!(app.calendar_anchor, january);
        });
    });
}

#[gpui::test]
fn calendar_overflow_stays_in_a_dismissible_day_popup(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, size};

    let source = (0..8)
        .map(|index| format!("- TODO Task {index}\n  SCHEDULED: <2026-12-01 Tue>\n"))
        .collect::<String>();
    let (_tmp, view, mut window) = open_graph(cx, &source);
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.root = Some(app.store.as_ref().unwrap().root().to_owned())
        });
    });
    window.simulate_resize(size(px(1120.), px(550.)));
    window.simulate_keystrokes("c");
    let more = window.debug_bounds("calendar-more-2026-12-01").unwrap();
    window.simulate_click(more.center(), Modifiers::default());
    assert!(window.debug_bounds("calendar-day-popup").is_some());
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.calendar_popup, Some(app.today));
        assert!(app.entries.is_empty());
    });
    window.simulate_keystrokes("escape");
    window.update(|_, cx| assert!(view.read(cx).calendar_popup.is_none()));
    window.simulate_click(more.center(), Modifiers::default());
    window.simulate_click(point(px(230.), px(12.)), Modifiers::default());
    window.update(|_, cx| assert!(view.read(cx).calendar_popup.is_none()));
}

#[gpui::test]
fn calendar_undo_can_be_clicked_over_the_day_popup(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, size};
    use logseq_graph::domain::TaskMarker;

    let source = (0..8)
        .map(|index| format!("- TODO Task {index}\n  SCHEDULED: <2026-12-30 Wed>\n"))
        .collect::<String>();
    let (_tmp, view, mut window) = open_graph(cx, &source);
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.root = Some(app.store.as_ref().unwrap().root().to_owned())
        });
    });
    window.simulate_resize(size(px(1120.), px(550.)));
    window.simulate_keystrokes("c");
    let more = window.debug_bounds("calendar-more-2026-12-30").unwrap();
    window.simulate_click(more.center(), Modifiers::default());
    let popup = window.debug_bounds("calendar-day-popup").unwrap();
    let complete = window.debug_bounds("calendar-complete-7").unwrap().center();
    window.simulate_click(complete, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(
            view.read(cx)
                .tasks
                .iter()
                .any(|task| task.status == TaskMarker::Done)
        );
    });
    let undo = window.debug_bounds("undo-status").unwrap().center();
    assert!(popup.contains(&undo));
    window.simulate_click(undo, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(
            view.read(cx)
                .tasks
                .iter()
                .all(|task| task.status == TaskMarker::Todo)
        );
    });
}

#[gpui::test]
fn list_and_calendar_toolbars_show_only_search(cx: &mut gpui::TestAppContext) {
    let (_tmp, _, mut window) = open_graph_sized(cx, "- DOING Journal #Client\n", 1120., 740.);
    for keys in ["1", "c"] {
        window.simulate_keystrokes(keys);
        assert!(window.debug_bounds("toolbar-search").is_some());
        assert!(window.debug_bounds("toolbar-tag").is_none());
        assert!(window.debug_bounds("toolbar-theme").is_none());
    }
}

#[gpui::test]
fn search_matches_inline_tags_across_planning_and_terminal_rows(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (_tmp, view, mut window) = open_rooted_graph(
        cx,
        concat!(
            "- DOING Journal draft #Client\n",
            "- DOING Unrelated #Other\n",
            "- DOING Mockups #Client\n",
            "- DONE Journal sent #client\n",
            "  :LOGBOOK:\n  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 10:00]\n  :END:\n",
            "- DONE Unrelated old #archive\n",
            "- TODO Later #elsewhere\n",
        ),
    );
    let titles = |window: &mut gpui::VisualTestContext| {
        window.update(|_, cx| {
            let app = view.read(cx);
            app.entries
                .iter()
                .filter_map(|entry| entry.task_index())
                .map(|index| app.tasks[index].title.clone())
                .collect::<Vec<_>>()
        })
    };

    window.simulate_keystrokes("/ c l i e n t");
    window.run_until_parked();
    assert_eq!(
        titles(&mut window),
        [
            "Journal draft #Client",
            "Mockups #Client",
            "Journal sent #client"
        ]
    );
    window.simulate_keystrokes("space j");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "client j");
        assert!(app.selected.is_none());
        assert_eq!(app.view_count(View::Today), 3);
    });
    assert_eq!(
        titles(&mut window),
        ["Journal draft #Client", "Journal sent #client"]
    );
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Status(TaskMarker::Done), window, cx)
        });
    });
    window.run_until_parked();
    assert_eq!(titles(&mut window), ["Journal sent #client"]);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(titles(&mut window).len(), 2);
}

#[gpui::test]
fn search_stays_keyboard_accessible_when_task_rows_scroll(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let source: String = (0..100)
        .map(|index| format!("- DOING Journal {index}\n"))
        .collect();
    let (_tmp, view, mut window) = open_graph(cx, &source);
    let scroll = |window: &mut gpui::VisualTestContext| {
        window.update(|_, cx| view.read(cx).list.scroll_to_end());
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone().into_element()
        });
        window.update(|_, cx| {
            assert!(view.read(cx).list.logical_scroll_top().item_ix > 0);
        });
    };

    window.simulate_keystrokes("/ j");
    scroll(&mut window);
    window.simulate_keystrokes("escape");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert!(app.filters.input.read(cx).value().is_empty());
    });
    window.simulate_keystrokes("escape");
    scroll(&mut window);
    window.simulate_keystrokes("/");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert!(app.list.logical_scroll_top().item_ix > 0);
    });
}

#[gpui::test]
fn search_placeholder_names_the_view_it_filters(cx: &mut gpui::TestAppContext) {
    let chinese = locale("zh-CN");
    let english = locale("en");
    let (_tmp, view, mut window) = open_graph_in(cx, chinese, "- DOING Renew passport\n");
    let placeholder = |window: &mut gpui::VisualTestContext| {
        window.update(|_, cx| {
            view.read(cx)
                .filters
                .input
                .read(cx)
                .presentation()
                .placeholder()
                .to_string()
        })
    };
    assert_eq!(placeholder(&mut window), "筛选今天…");

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Upcoming, window, cx))
    });
    assert_eq!(placeholder(&mut window), "筛选即将到期…");

    // The language change re-reads the message for the view selected now, not for Today.
    window.update(|window, cx| view.update(cx, |app, cx| app.switch_language(english, window, cx)));
    assert_eq!(placeholder(&mut window), "Filter Upcoming…");

    window.update(|window, cx| view.update(cx, |app, cx| app.switch_view(View::Today, window, cx)));
    assert_eq!(placeholder(&mut window), "Filter Today…");
}

#[gpui::test]
fn an_active_filter_keeps_naming_the_view_it_filters(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph_in(
        cx,
        locale("zh-CN"),
        "- DOING Renew passport\n- DOING Book a table\n",
    );
    let draw = |window: &mut gpui::VisualTestContext| {
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone().into_element()
        });
    };

    draw(&mut window);
    // An empty field names its view in the placeholder, so nothing sits beside the glyph yet.
    assert!(window.debug_bounds("search-scope-今天").is_none());

    window.simulate_keystrokes("/ r e n e w");
    draw(&mut window);
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.filters.is_active());
        assert!(app.search_focused(window, cx));
    });
    let scope = window
        .debug_bounds("search-scope-今天")
        .expect("the query names the view it filters");
    let field = window
        .debug_bounds("toolbar-search")
        .expect("the search field");
    // The whole label, not just its middle: a name that straddled the field's edge would be
    // clipped to nothing while this test still passed.
    assert!(
        scope.left() >= field.left()
            && scope.right() <= field.right()
            && scope.top() >= field.top()
            && scope.bottom() <= field.bottom(),
        "the view name stays inside the field: {scope:?} in {field:?}"
    );

    // The name follows the view while the same query keeps filtering whatever is on screen.
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Upcoming, window, cx))
    });
    draw(&mut window);
    window.update(|_, cx| assert!(view.read(cx).filters.is_active()));
    assert!(window.debug_bounds("search-scope-即将到期").is_some());
    assert!(window.debug_bounds("search-scope-今天").is_none());

    // Clearing gives the scope back to the placeholder alone.
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.clear_filter(window, cx);
        })
    });
    draw(&mut window);
    assert!(window.debug_bounds("search-scope-即将到期").is_none());
}

#[gpui::test]
fn arrow_down_enters_search_results_and_enter_opens_the_selected_row(
    cx: &mut gpui::TestAppContext,
) {
    let (_tmp, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Alpha report\n- DOING Beta report\n- DOING Gamma other\n",
    );
    let filtered = |window: &mut gpui::VisualTestContext| {
        window.update(|_, cx| {
            let app = view.read(cx);
            app.entries
                .iter()
                .filter_map(|entry| entry.task_index())
                .map(|index| app.tasks[index].id().clone())
                .collect::<Vec<_>>()
        })
    };

    window.simulate_keystrokes("/ r e p o r t");
    window.run_until_parked();
    let rows = filtered(&mut window);
    assert_eq!(
        rows.len(),
        2,
        "the query filters the list to its two matches"
    );
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
        assert!(app.selected.is_none());
        assert!(!app.focus.is_focused(window));
    });

    window.simulate_keystrokes("down");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.filters.input.read(cx).value().as_ref(),
            "report",
            "entering the results keeps the query"
        );
        assert_eq!(app.selected.as_ref(), Some(&rows[0]));
        assert!(!app.search_focused(window, cx));
        assert!(app.focus.is_focused(window));
    });

    window.simulate_keystrokes("down");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected.as_ref(), Some(&rows[1]));
    });

    window.simulate_keystrokes("up");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected.as_ref(), Some(&rows[0]));
    });

    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.editor.as_ref().map(|editor| editor.task.clone()),
            Some(rows[0].clone())
        );
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
        assert_eq!(app.view, View::Today);
    });
}

#[gpui::test]
fn enter_from_the_search_box_opens_the_first_match(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Alpha report\n- DOING Beta report\n- DOING Gamma other\n",
    );
    window.simulate_keystrokes("/ r e p o r t");
    window.run_until_parked();
    let first = window.update(|_, cx| {
        let app = view.read(cx);
        let index = app
            .entries
            .iter()
            .find_map(|entry| entry.task_index())
            .expect("the query has a match");
        app.tasks[index].id().clone()
    });

    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.editor.as_ref().map(|editor| editor.task.clone()),
            Some(first)
        );
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
    });
}

#[gpui::test]
fn typing_after_moving_into_search_results_returns_to_the_search_box(
    cx: &mut gpui::TestAppContext,
) {
    let (_tmp, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Alpha report\n- DOING Beta report\n- DOING Gamma other\n",
    );
    window.simulate_keystrokes("/ r e p o r t");
    window.run_until_parked();
    window.simulate_keystrokes("down");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.selected.is_some());
        assert!(app.focus.is_focused(window));
    });

    window.simulate_keystrokes("space a");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(
            app.search_focused(window, cx),
            "typing returns the keyboard to the search box"
        );
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report a");
        assert!(
            app.selected.is_none(),
            "refining the query clears the old selection"
        );
        assert!(app.editor.is_none());
    });

    // A letter bound to nothing in the list refines the query while a result is selected.
    let statuses = window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .map(|task| task.status)
            .collect::<Vec<_>>()
    });
    window.simulate_keystrokes("down q");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report aq");
        assert_eq!(
            app.tasks.iter().map(|task| task.status).collect::<Vec<_>>(),
            statuses,
            "typing q refines the query instead of acting on the row"
        );
    });
}

#[gpui::test]
fn an_active_filter_kept_across_a_view_switch_stays_visible_and_clears_from_its_button(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{Modifiers, point, size};
    use logseq_graph::domain::TaskMarker;

    let (_tmp, view, mut window) = open_graph_in(
        cx,
        locale("en"),
        "- DOING Alpha report\n- DOING Beta report\n- DOING Gamma other\n",
    );
    let draw = |window: &mut gpui::VisualTestContext| {
        window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
            view.clone().into_element()
        });
    };

    window.simulate_keystrokes("/ r e p o r t");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Status(TaskMarker::Doing), window, cx)
        })
    });
    draw(&mut window);
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.filters.is_active());
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
        assert!(!app.search_focused(window, cx));
        assert!(app.focus.is_focused(window));
    });
    assert!(window.debug_bounds("search-scope-DOING").is_some());
    let clear = window
        .debug_bounds("search-clear")
        .expect("the active filter offers a clear control");
    let field = window
        .debug_bounds("toolbar-search")
        .expect("the search field");
    assert!(
        clear.left() >= field.right(),
        "the clear control sits beside the field: {clear:?} beside {field:?}"
    );

    // A view shortcut still wins while no result row is selected; the query stays across it.
    window.simulate_keystrokes("c");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.view, View::Calendar);
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
    });
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Status(TaskMarker::Doing), window, cx)
        })
    });
    draw(&mut window);

    // Arrow keys still move the selection through the filtered rows; a typed letter then returns
    // to the box and refines the query.
    window.simulate_keystrokes("down");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.selected.as_ref(),
            app.entries
                .iter()
                .find_map(|entry| entry.task_index())
                .map(|index| app.tasks[index].id())
        );
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
        assert!(app.focus.is_focused(window));
    });
    window.simulate_keystrokes("b");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "reportb");
    });

    draw(&mut window);
    let clear = window.debug_bounds("search-clear").expect("still filtered");
    window.simulate_click(clear.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(!app.filters.is_active());
        assert!(app.filters.input.read(cx).value().is_empty());
        assert_eq!(app.view, View::Status(TaskMarker::Doing));
        assert_eq!(app.entries.iter().filter_map(|e| e.task_index()).count(), 3);
        assert!(app.search_focused(window, cx));
    });
    draw(&mut window);
    assert!(window.debug_bounds("search-clear").is_none());
    assert!(window.debug_bounds("search-scope-DOING").is_none());
}

#[gpui::test]
fn ctrl_or_cmd_f_focuses_the_search_box_from_the_list(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) =
        open_rooted_graph(cx, "- DOING Alpha report\n- DOING Beta report\n");
    window.simulate_keystrokes("j");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.selected.is_some());
        assert!(app.focus.is_focused(window));
    });

    for keys in ["ctrl-f", "cmd-f"] {
        window.simulate_keystrokes(keys);
        window.update(|window, cx| {
            let app = view.read(cx);
            assert!(app.search_focused(window, cx), "after {keys}");
            assert!(app.filters.input.read(cx).value().is_empty());
        });
        window.simulate_keystrokes("escape");
        window.update(|window, cx| {
            assert!(
                view.read(cx).focus.is_focused(window),
                "escape leaves the empty field after {keys}"
            );
        });
    }
}

#[gpui::test]
fn completed_rows_keep_their_content_height_at_the_bottom(cx: &mut gpui::TestAppContext) {
    use gpui::{ListOffset, point, px, size};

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
    let (_tmp, mut store) = graph(&source);
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    let root = graph_root(&_tmp);
    cx.update(gpui_component::init);
    let (view, mut window) = window_view(cx, |window, cx| {
        let mut app = TodoApp::with_clock(Locale::resolve(None), fixture_clock, window, cx);
        app.store = Some(store);
        app.root = Some(root);
        app.tasks = tasks;
        app
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_any_element()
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
        view.clone().into_any_element()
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
        view.clone().into_any_element()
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
        view.update(cx, |app, cx| app.apply_external(tasks, cx));
    });
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_any_element()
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

#[gpui::test]
fn today_interleaves_visible_child_rows_and_notes_in_source_order(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source = "- DOING Parent\n  - Before\n  - DOING Child\n  - Between\n  - DOING Second child\n  - After\n";
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[1].title, "Child");
        assert_eq!(app.tasks[2].title, "Second child");
    });
    let first = "task-row-1";
    let second = "task-row-2";
    let mut y = |selector| window.debug_bounds(selector).unwrap().origin.y;
    assert!(y("task-child-0") < y(first));
    assert!(y(first) < y("task-child-1"));
    assert!(y("task-child-1") < y(second));
    assert!(y(second) < y("task-child-2"));
    assert_eq!(
        window.debug_bounds("task-child-0").unwrap().origin.x,
        window.debug_bounds("task-child-2").unwrap().origin.x
    );

    let toggle = window.debug_bounds("toggle-subtasks").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds(first).is_none());
    assert!(window.debug_bounds("task-child-2").is_none());
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
}

#[gpui::test]
fn task_rows_preview_nested_bullets_under_their_task(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(
        cx,
        concat!(
            "- DOING Parent\n",
            "  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - First step\n",
            "    - A detail\n",
            "  - Second step\n",
        ),
    );
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    let bounds = window
        .debug_bounds("task-children")
        .expect("a task with nested bullets paints its preview");
    assert!(
        bounds.size.height >= px(60.) && bounds.size.height <= px(96.),
        "three bullets paint an outline, not a two-line preview: {:?}",
        bounds.size.height
    );
    window.update(|_, cx| {
        let parent = view
            .read(cx)
            .tasks
            .iter()
            .find(|task| task.title == "Parent")
            .unwrap();
        assert_eq!(parent.children().len(), 3);
    });
}

#[gpui::test]
fn logseq_directives_render_in_both_task_outlines(cx: &mut gpui::TestAppContext) {
    let source = include_str!("../../../fixtures/begin-blocks/pages/Directive blocks.md");
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.locale = Locale::available()
                .find(|locale| locale.code() == "zh-CN")
                .unwrap();
            cx.notify();
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let task = app.tasks.first().unwrap();
        assert_eq!(task.children().len(), 4, "comments are not preview bullets");
        assert_eq!(task.outline().len(), 4, "comments are not outline bullets");
        assert!(task.directives().starts_with("#+BEGIN_TIP\n"));
        let text = task.children()[0].text();
        assert!(text.contains("[[Local coding models]]。\n\nThis is a second paragraph"));
        assert!(text.ends_with("#+END_QUOTE"));
        assert_eq!(text, task.outline()[0].bullet().text());
        assert!(task.children()[3].text().contains("\n    println!"));
    });
    for view in ["list", "outline"] {
        let quote = window.debug_bounds("directive-quote").expect(view);
        assert!(
            quote.size.height > px(42.),
            "{view} lays out both quote paragraphs"
        );
        assert!(window.debug_bounds("directive-note").is_some(), "{view}");
        assert!(window.debug_bounds("directive-tip").is_some(), "{view}");
        assert!(window.debug_bounds("directive-warning").is_some(), "{view}");
        for label in [
            "directive-label-Note",
            "directive-label-Tip",
            "directive-label-Warning",
        ] {
            assert!(window.debug_bounds(label).is_some(), "{view}: {label}");
        }
        assert!(window.debug_bounds("directive-literal").is_some(), "{view}");
        if view == "list" {
            window.simulate_keystrokes("j e");
            window.run_until_parked();
            assert!(window.debug_bounds("task-outline").is_some());
            assert!(window.debug_bounds("task-children").is_none());
        }
    }
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
}

#[gpui::test]
fn nested_directives_render_in_callouts_but_comments_are_hidden(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - #+BEGIN_TIP\n    #+BEGIN_COMMENT\n    Hidden\n    #+END_COMMENT\n    #+BEGIN_NOTE\n    Visible\n    #+END_NOTE\n    #+END_TIP\n",
    );
    window.run_until_parked();
    let tip = window.debug_bounds("directive-tip").unwrap();
    let note = window
        .debug_bounds("directive-note")
        .expect("nested callout");
    assert!(tip.contains(&note.center()));
    assert!(
        tip.size.height < note.size.height + px(40.),
        "the comment source must not take up space above the note: {tip:?}, {note:?}"
    );
}

#[gpui::test]
fn task_rows_without_nested_bullets_paint_no_preview(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(cx, "- DOING Solo\n");
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    assert!(window.debug_bounds("task-children").is_none());
}

#[gpui::test]
fn calendar_chip_selects_its_task_and_closes_the_day_popup(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, px, size};

    let source = (0..8)
        .map(|index| format!("- TODO Task {index}\n  SCHEDULED: <2026-12-01 Tue>\n"))
        .collect::<String>();
    let (_tmp, view, mut window) = open_graph(cx, &source);
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.root = Some(app.store.as_ref().unwrap().root().to_owned())
        });
    });
    window.simulate_resize(size(px(1120.), px(550.)));
    window.simulate_keystrokes("c");
    let more = window.debug_bounds("calendar-more-2026-12-01").unwrap();
    window.simulate_click(more.center(), Modifiers::default());
    let complete = window.debug_bounds("calendar-complete-7").unwrap();
    window.simulate_click(
        point(complete.right() + px(40.), complete.center().y),
        Modifiers::default(),
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.calendar_popup.is_none());
        let editor = app.editor.as_ref().expect("the chip opens the task");
        assert_eq!(&editor.task, app.tasks[7].id());
        assert!(
            app.tasks
                .iter()
                .all(|task| task.status == logseq_graph::domain::TaskMarker::Todo)
        );
    });
}

#[gpui::test]
fn nested_bullets_indent_one_step_per_level(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) =
        open_graph(cx, "- DOING Parent\n  - First step\n    - A detail\n");
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    let first = window.debug_bounds("task-child-0").unwrap();
    let nested = window.debug_bounds("task-child-1").unwrap();
    assert_eq!(
        nested.left() - first.left(),
        px(26.),
        "one outline level steps in 26px: {first:?} -> {nested:?}"
    );
}

#[gpui::test]
fn a_note_and_a_nested_task_step_in_together(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(cx, "- DOING Parent\n  - DOING Child\n  - A note\n");
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    let child = window.debug_bounds("task-row-1").unwrap();
    let note = window.debug_bounds("task-child-0").unwrap();
    assert_eq!(
        child.left(),
        note.left(),
        "a nested task and a nested note are the same bullet, so they indent alike: {child:?} -> {note:?}"
    );
}

#[gpui::test]
fn notes_carry_the_same_open_control_as_their_task(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, size};

    let (_tmp, view, mut window) = open_graph(cx, "- DOING Parent\n  - A note\n  - Another note\n");
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    let opens = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"open-task".into()).len()
    });
    assert_eq!(
        opens, 3,
        "the task and each of its notes reveal their own control"
    );
    let note_open = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"open-task".into())
            .last()
            .unwrap()
            .bounds()
    });
    window.simulate_click(note_open.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app
            .editor
            .as_ref()
            .expect("a note opens the task it hangs under");
        let index = app.task_index(&editor.task).unwrap();
        assert_eq!(app.tasks[index].title, "Parent");
    });
}

#[gpui::test]
fn row_hover_actions_edit_the_task_without_opening_details(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Report\n  SCHEDULED: <2026-12-01 Tue> DEADLINE: <2026-12-01 Tue>\n",
    );
    let click = |window: &mut gpui::VisualTestContext, selector| {
        let target = window.debug_bounds(selector).unwrap();
        window.simulate_click(target.center(), Modifiers::default());
        window.run_until_parked();
    };
    click(&mut window, "row-action-scheduled");
    click(&mut window, "row-date-tomorrow");
    click(&mut window, "row-action-deadline");
    click(&mut window, "row-date-clear");
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2026-12-02 Wed>"), "{page}");
    assert!(!page.contains("DEADLINE:"), "{page}");
}

#[gpui::test]
fn the_row_edit_button_opens_the_task_editor(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING Plain task\n");
    let edit = window.debug_bounds("row-action-edit").unwrap();
    window.simulate_click(edit.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).editor.is_some()));
}

#[gpui::test]
fn task_popover_items_align_with_their_triggers(cx: &mut gpui::TestAppContext) {
    use gpui::{Bounds, Modifiers, Pixels};

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING [#A] Report\n  SCHEDULED: <2026-12-01 Tue> DEADLINE: <2026-12-02 Wed>\n",
    );
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.workflow = super::super::workflow::Workflow::Todo;
            cx.notify();
        })
    });
    let open = |window: &mut gpui::VisualTestContext, bounds: Bounds<Pixels>| {
        window.simulate_click(bounds.center(), Modifiers::default());
        window.run_until_parked();
    };
    let dismiss = |window: &mut gpui::VisualTestContext| {
        window.simulate_keystrokes("escape");
        window.run_until_parked();
    };
    let measure = |window: &mut gpui::VisualTestContext,
                   context: &str,
                   trigger: Bounds<Pixels>,
                   choices: &[&'static str]| {
        for &choice in choices {
            let delta = window.debug_bounds(choice).unwrap().left() - trigger.left();
            eprintln!("{context} {choice} left delta: {delta:?}");
            assert_eq!(delta, px(0.), "{context} {choice}");
        }
    };
    let date_choices = [
        "date-option-today",
        "date-option-tomorrow",
        "date-option-pick",
        "date-option-clear",
    ];
    let priority_choices = [
        "priority-choice-A",
        "priority-choice-B",
        "priority-choice-C",
        "priority-choice-none",
    ];

    for (action, surface, choice) in [
        (
            "row-action-scheduled",
            "row-planning-menu",
            "date-option-today",
        ),
        (
            "row-action-deadline",
            "row-planning-menu",
            "date-option-today",
        ),
    ] {
        let trigger = window.debug_bounds(action).unwrap();
        open(&mut window, trigger);
        let menu = window.debug_bounds(surface).unwrap();
        let item = window.debug_bounds(choice).unwrap();
        eprintln!(
            "{action} item left delta: {:?}; menu right delta: {:?}",
            item.left() - trigger.left(),
            menu.right() - trigger.right(),
        );
        assert_eq!(menu.right(), trigger.right(), "{action}");
        measure(&mut window, action, item, &date_choices);
        dismiss(&mut window);
    }

    for detail in [false, true] {
        if detail {
            window.simulate_keystrokes("j e");
            window.run_until_parked();
            let status = window.debug_bounds("task-status-pill").unwrap();
            open(&mut window, status);
            measure(
                &mut window,
                "detail status",
                status,
                &[
                    "status-choice-TODO",
                    "status-choice-DOING",
                    "status-choice-DONE",
                    "status-choice-CANCELED",
                ],
            );
            dismiss(&mut window);
        }
        let priority = window.debug_bounds("priority-flag-content").unwrap();
        open(&mut window, priority);
        if detail {
            measure(&mut window, "detail priority", priority, &priority_choices);
        } else {
            let trigger = window.debug_bounds("task-priority").unwrap();
            let menu = window.debug_bounds("task-picker-surface").unwrap();
            assert_eq!(
                menu.right(),
                trigger.right(),
                "list priority: the menu opens leftwards from the row-end flag"
            );
        }
        dismiss(&mut window);
        for (kind, selector) in [
            (
                "scheduled",
                if detail {
                    "date-tag-scheduled"
                } else {
                    "view-date-scheduled"
                },
            ),
            ("deadline", "date-tag-deadline"),
        ] {
            let tag = window.debug_bounds(selector).unwrap();
            open(&mut window, tag);
            let context = if detail { "detail" } else { "list" };
            measure(
                &mut window,
                &format!("{context} {kind}"),
                tag,
                &date_choices,
            );
            dismiss(&mut window);
        }
    }
}

#[gpui::test]
fn detail_status_menu_includes_canceled(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, _view, mut window) = open_rooted_graph(cx, "- DOING Report\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let trigger = window.debug_bounds("task-status-pill").unwrap();
    window.simulate_click(trigger.center(), Modifiers::default());
    window.run_until_parked();
    let canceled = window.debug_bounds("status-choice-CANCELED").unwrap();
    assert_eq!(canceled.size.width, trigger.size.width);
    assert_eq!(canceled.left(), trigger.left());
    window.simulate_click(canceled.center(), Modifiers::default());
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("CANCELED Report"), "{page}");
}

#[gpui::test]
fn the_priority_flag_trails_the_title(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(cx, "- DOING [#A] Priced task\n");
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    let flag = window.debug_bounds("task-priority").unwrap();
    let title = window.debug_bounds("task-title").unwrap();
    let edit = window.debug_bounds("row-action-edit").unwrap();
    assert!(
        title.right() <= flag.left(),
        "the flag sits after the title: {title:?} -> {flag:?}"
    );
    assert!(
        flag.right() <= edit.left(),
        "the edit button sits after the flag: {flag:?} -> {edit:?}"
    );
    assert_eq!(
        flag.size.height, edit.size.height,
        "the flag and edit button share one height: {flag:?} -> {edit:?}"
    );
    assert!(
        (flag.center().y - edit.center().y).abs() <= px(0.5),
        "the flag and edit button share one vertical center: {flag:?} -> {edit:?}"
    );
}

#[gpui::test]
fn status_pills_leave_the_same_room_for_priority_title_and_metadata(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};
    use logseq_graph::domain::TaskMarker;

    let (_tmp, view, mut window) = open_graph(
        cx,
        concat!(
            "- TODO [#A] Plan the review\n  SCHEDULED: <2026-12-01 Tue>\n",
            "- DOING Write the brief\n  SCHEDULED: <2026-12-01 Tue>\n",
            "- DONE [#B] Share the brief\n  SCHEDULED: <2026-12-01 Tue>\n",
            "- CANCELED [#C] Book a second review\n  SCHEDULED: <2026-12-01 Tue>\n",
            "- IN-PROGRESS Prepare the slides\n  SCHEDULED: <2026-12-01 Tue>\n",
        ),
    );
    let mut expected_columns = None;
    for (marker, priority_selector) in [
        (TaskMarker::Todo, "task-priority"),
        (TaskMarker::Doing, "task-priority-slot"),
        (TaskMarker::Done, "task-priority"),
        (TaskMarker::Canceled, "task-priority"),
        (TaskMarker::InProgress, "task-priority-slot"),
    ] {
        window.update(|window, cx| {
            view.update(cx, |app, cx| {
                app.switch_view(View::Status(marker), window, cx);
            });
        });
        window.draw(point(px(0.), px(0.)), size(px(860.), px(550.)), |_, _| {
            view.clone().into_element()
        });

        let pill = window.debug_bounds("task-status-pill").unwrap();
        let priority = window.debug_bounds(priority_selector).unwrap();
        let title = window.debug_bounds("task-title").unwrap();
        let metadata = window.debug_bounds("task-metadata").unwrap();
        assert_eq!(title.left() - pill.right(), px(8.), "{marker:?}");
        assert_eq!(metadata.left(), title.left(), "{marker:?}");
        assert!(
            title.right() <= priority.left(),
            "{marker:?}: the priority slot moved to the row's end"
        );
        let columns = (
            pill.size.width,
            priority.size.width,
            title.left() - pill.left(),
        );
        assert_eq!(
            columns,
            *expected_columns.get_or_insert(columns),
            "{marker:?}"
        );
    }
}

#[gpui::test]
fn task_row_slots_align_for_every_status_with_or_without_priority(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};
    use logseq_graph::domain::TaskMarker;

    let mut expected = [None; 2];
    let mut widest_label = [px(0.); 2];
    for marker in TaskMarker::ALL {
        let mut title_edges = [px(0.); 2];
        for (priority_marker, priority_selector) in
            [("", "task-priority-slot"), ("[#A] ", "task-priority")]
        {
            let source = format!("- {} {priority_marker}Task title\n", marker.as_str());
            let (_tmp, view, mut window) = open_graph_sized(cx, &source, 860., 550.);
            window.update(|window, cx| {
                view.update(cx, |app, cx| {
                    app.switch_view(View::Status(marker), window, cx)
                });
            });
            for (index, (width, height)) in [(860., 550.), (1280., 800.)].into_iter().enumerate() {
                let viewport = size(px(width), px(height));
                window.simulate_resize(viewport);
                window.draw(point(px(0.), px(0.)), viewport, |_, _| {
                    view.clone().into_element()
                });

                let scenario =
                    format!("{marker:?}, priority {priority_marker:?}, {width}x{height}");
                let [row, circle, status, label, priority, title] = [
                    "task-row-0",
                    "task-status-circle",
                    "task-status-pill",
                    "task-status-label",
                    priority_selector,
                    "task-title",
                ]
                .map(|selector| {
                    window
                        .debug_bounds(selector)
                        .unwrap_or_else(|| panic!("{scenario}: missing {selector}"))
                });
                assert!(
                    circle.right() <= status.left(),
                    "{scenario}: circle and status overlap"
                );
                assert!(
                    status.right() <= title.left(),
                    "{scenario}: status and title overlap"
                );
                assert!(
                    title.right() <= priority.left(),
                    "{scenario}: title and priority overlap"
                );
                assert!(
                    title.size.width > px(0.),
                    "{scenario}: no room for the title"
                );
                assert!(
                    status.left() < label.left() && label.right() < status.right(),
                    "{scenario}: status label does not fit inside its pill"
                );
                assert!(
                    (label.center().x - status.center().x).abs() <= px(1.),
                    "{scenario}: status label is not centered"
                );
                let slots = (
                    circle.size.width,
                    status.size.width,
                    priority.size.width,
                    title.left() - row.left(),
                );
                assert_eq!(slots, *expected[index].get_or_insert(slots), "{scenario}");
                if priority_marker.is_empty() {
                    title_edges[index] = title.left();
                } else {
                    assert_eq!(title.left(), title_edges[index], "{scenario}");
                }
                widest_label[index] = widest_label[index].max(label.size.width);
            }
        }
    }
    let [narrow, wide] = expected.map(|columns| {
        let (_, status, priority, _) = columns.unwrap();
        (status, priority)
    });
    assert_eq!(narrow, wide, "fixed slots do not stretch with the window");
    for label_width in widest_label {
        let extra = narrow.0 - label_width;
        assert!(
            (extra - px(10.)).abs() <= px(1.),
            "unexpected pill padding: {extra:?}"
        );
    }
}

#[gpui::test]
fn a_task_without_priority_keeps_the_slot_and_can_add_one(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (tmp, _view, mut window) = open_rooted_graph(
        cx,
        "- DOING [#A] Priced task\n  SCHEDULED: <2026-12-01 Tue>\n- TODO Plain task\n  SCHEDULED: <2026-12-01 Tue>\n",
    );
    let flag = window.debug_bounds("task-priority").unwrap();
    let slot = window.debug_bounds("task-priority-slot").unwrap();
    let title = window.debug_bounds("task-title").unwrap();
    assert_eq!(
        flag.left(),
        slot.left(),
        "the empty slot keeps the flag's column: {flag:?} -> {slot:?}"
    );
    assert!(
        title.right() <= slot.left(),
        "the slot sits after an unprioritised title: {slot:?} -> {title:?}"
    );

    window.simulate_click(slot.center(), Modifiers::default());
    window.run_until_parked();
    let choice = window
        .debug_bounds("priority-choice-B")
        .expect("the picker lists B");
    window.simulate_click(choice.center(), Modifiers::default());
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&tmp)).unwrap();
    assert!(page.contains("TODO [#B] Plain task"), "{page}");
}

#[gpui::test]
fn the_priority_picker_moves_with_arrows_and_enter(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (tmp, _view, mut window) =
        open_rooted_graph(cx, "- TODO Plain task\n  SCHEDULED: <2026-12-01 Tue>\n");
    let slot = window.debug_bounds("task-priority-slot").unwrap();
    window.simulate_click(slot.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&tmp)).unwrap();
    assert!(page.contains("TODO [#B] Plain task"), "{page}");
}

#[gpui::test]
fn a_prioritised_row_keeps_its_metadata_on_the_title_edge(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(
        cx,
        "- DOING [#A] Review the launch brief\n  SCHEDULED: <2030-01-02 Wed>\n",
    );
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    let title = window.debug_bounds("task-title").unwrap();
    let metadata = window.debug_bounds("task-metadata").unwrap();
    assert!(
        (metadata.left() - title.left()).abs() <= px(1.),
        "the metadata keeps the title's left edge: {title:?} -> {metadata:?}"
    );
}

#[gpui::test]
fn rows_without_metadata_keep_a_single_line(cx: &mut gpui::TestAppContext) {
    use gpui::{point, size};

    let (_tmp, view, mut window) = open_graph(cx, "- DOING Plain task\n");
    window.draw(point(px(0.), px(0.)), size(px(1280.), px(800.)), |_, _| {
        view.clone().into_element()
    });
    assert!(
        window.debug_bounds("task-metadata").is_none(),
        "an empty metadata strip is omitted instead of leaving a blank line"
    );
}

#[gpui::test]
fn a_row_marks_only_the_date_that_matches_the_view(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Submit report\n  SCHEDULED: <2026-12-05 Sat>\n  DEADLINE: <2026-12-03 Thu>\n",
    );
    assert!(window.debug_bounds("view-date-deadline").is_some());
    assert!(window.debug_bounds("view-date-scheduled").is_none());

    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Status(TaskMarker::Doing), window, cx)
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("task-metadata").is_some());
    assert!(window.debug_bounds("view-date-deadline").is_none());
}

/// A written repeater is a row's own fact: it appears where the dates appear, and a task without
/// one reads exactly as it did before there was a repeater to show.
#[gpui::test]
fn a_repeating_task_says_how_often_below_its_title(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_graph(
        cx,
        concat!(
            "- DOING Weekly\n  SCHEDULED: <2026-12-01 Tue .+1w>\n",
            "- DOING Monthly\n  DEADLINE: <2026-12-03 Thu ++1m>\n",
            "- DOING Plain\n  SCHEDULED: <2026-12-01 Tue>\n",
        ),
    );
    // The repeater sits in the metadata strip, so it never becomes a line of its own: every row
    // here has one strip whether or not it repeats.
    let rows = ["task-row-0", "task-row-1", "task-row-2"].map(|row| window.debug_bounds(row));
    assert!(rows.iter().all(Option::is_some));
    let height = |bounds: Option<gpui::Bounds<gpui::Pixels>>| bounds.unwrap().size.height;
    assert_eq!(
        height(rows[0]),
        height(rows[2]),
        "a repeater must not add a line to the row"
    );
    // The repeater is text in the row, not a bare glyph: the row says the rhythm in the reader's
    // language, and the rule itself stays a hover away. Asserted against the locale the app
    // resolved to, so the test holds in any language this machine runs in.
    let locale = view.read_with(&window, |app, _| app.locale);
    let weekly = Repeat::new(Cadence::UntilFuture, 1, RepeatUnit::Week);
    let said = locale.repeat_rhythm(weekly);
    assert!(!said.is_empty(), "a rhythm must have words");
    assert_ne!(
        said,
        weekly.spelling(),
        "the row shows words, not the grammar"
    );
    // A count above one is stated as a count, not swallowed by a rhythm name.
    let every_three = Repeat::new(Cadence::Once, 3, RepeatUnit::Day);
    assert!(
        locale.repeat_rhythm(every_three).contains('3'),
        "a three-day rhythm must say three: {}",
        locale.repeat_rhythm(every_three)
    );
    // And the tooltip names the written rule the words stand for.
    let twice = Repeat::new(Cadence::UntilFuture, 2, RepeatUnit::Week);
    let tooltip = locale.repeat_tooltip(twice, &twice.spelling());
    assert!(tooltip.contains(".+2w"), "{tooltip}");
}

/// Opening a repeating task shows its rhythm as a fifth field, and the hand-written editor changes
/// it: the round-trip a reader performs, from the detail pane to the file.
#[gpui::test]
fn the_detail_pane_sets_a_rhythm_with_the_hand_written_editor(cx: &mut gpui::TestAppContext) {
    let source = "- DOING Weekly\n  id:: 61111111-1111-1111-1111-111111111111\n  SCHEDULED: <2026-12-01 Tue .+1w>\n";
    let (graph, view, mut window) = open_graph(cx, source);
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    assert!(
        window.debug_bounds("task-fields").is_some(),
        "the detail pane renders its fields"
    );

    // A change with no draft open is a no-op: nothing is written behind the reader's back.
    let id = view.read_with(&window, |app, _| app.tasks[0].id().clone());
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.repeat_change(RepeatEditorAction::Count(2), cx);
        });
    });
    window.run_until_parked();
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);

    // Open the editor, change the rhythm, save it.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.open_repeat_editor(&id, cx);
            assert!(app.editor.as_ref().unwrap().repeat.is_some());
            app.repeat_change(RepeatEditorAction::Count(2), cx);
            app.repeat_change(RepeatEditorAction::Unit(RepeatUnit::Day), cx);
            app.repeat_change(RepeatEditorAction::Save, cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace("Tue .+1w", "Tue .+2d"),
        "saving the draft writes the spelled rhythm and keeps the date and the rest of the stamp"
    );
    // Saving closes the editor; the detail pane is still open on the task.
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            assert!(app.editor.as_ref().unwrap().repeat.is_none());
        });
    });

    // Clearing removes the rhythm and leaves the task's date alone.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.open_repeat_editor(&id, cx);
            app.repeat_change(RepeatEditorAction::Clear, cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace("Tue .+1w", "Tue"),
        "clearing the rhythm keeps the stamp"
    );
}

/// Every row of the repeat picker is reachable from the keyboard, and Enter takes it.
///
/// The four rhythms answered to arrows and then stopped: Enter had no binding in this context, so
/// the highlighted row could not be taken, and "自定义…" and "No repeat" were mouse-only.
#[gpui::test]
fn the_repeat_picker_moves_with_arrows_and_enter(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source = "- DOING Weekly\n  id:: 61111111-1111-1111-1111-111111111111\n  SCHEDULED: <2026-12-01 Tue .+1w>\n";
    let (graph, _view, mut window) = open_graph_sized(cx, source, 1120., 740.);
    window.update(|window, cx| {
        _view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    let field = window
        .debug_bounds("repeat-field")
        .expect("the repeat field");
    window.simulate_click(field.center(), Modifiers::default());
    window.run_until_parked();

    // The picker opens on the task's own rhythm (weekly), so one more step lands on monthly.
    window.simulate_keystrokes("down enter");
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace(".+1w", ".+1m"),
        "Enter takes the highlighted rhythm and keeps the cadence"
    );
}

/// The way out is a row like the rhythms, so the keyboard reaches it too.
#[gpui::test]
fn the_repeat_picker_clears_from_the_keyboard(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source = "- DOING Weekly\n  id:: 61111111-1111-1111-1111-111111111111\n  SCHEDULED: <2026-12-01 Tue .+1w>\n";
    let (graph, _view, mut window) = open_graph_sized(cx, source, 1120., 740.);
    window.update(|window, cx| {
        _view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    let field = window
        .debug_bounds("repeat-field")
        .expect("the repeat field");
    window.simulate_click(field.center(), Modifiers::default());
    window.run_until_parked();

    // The picker opens on the task's own rhythm (weekly, the second row). Two steps up walk off
    // the first rhythm and wrap onto the last row, which is the way out.
    window.simulate_keystrokes("up up enter");
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace(" .+1w", ""),
        "wrapping past the first rhythm reaches the way out, and Enter takes it"
    );
}

/// The repeat picker opens under the field that opened it, not at the window's corner.
///
/// A popover that loses its anchor lands at the window origin, which is what a reader sees as
/// "the menu flew to the top-left". The assertion is about the offset from the trigger, because
/// that is the part a window width cannot change.
#[gpui::test]
fn the_repeat_picker_opens_under_its_own_field(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    // The app's own window size: a popover is placed against the window it opens in, and the
    // anchor only breaks at the size a reader actually runs.
    let (_graph, view, mut window) = open_graph_sized(
        cx,
        "- DOING Weekly\n  id:: 61111111-1111-1111-1111-111111111111\n  SCHEDULED: <2026-12-01 Tue .+1w>\n",
        1120.,
        740.,
    );
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    eprintln!(
        "VIEWPORT {:?}",
        window.update(|window, _| window.viewport_size())
    );

    let trigger = window
        .debug_bounds("repeat-field")
        .expect("the repeat field");
    eprintln!("TRIGGER {trigger:?}");
    window.simulate_click(trigger.center(), Modifiers::default());
    window.run_until_parked();
    let menu = window
        .debug_bounds("repeat-picker-menu")
        .expect("the picker opens");
    eprintln!("MENU {menu:?}");
    // The menu hangs below the field and shares its left edge: the field is the last chip in a
    // wrapping row, and an unanchored popover would instead start near the window origin.
    assert!(
        menu.top() >= trigger.bottom() && menu.top() - trigger.bottom() <= gpui::px(12.),
        "the menu opens just under its field: trigger {trigger:?}, menu {menu:?}"
    );
    assert!(
        (menu.left() - trigger.left()).abs() <= gpui::px(240.),
        "the menu starts at its field, not the window corner: trigger {trigger:?}, menu {menu:?}"
    );
}

/// A repeat that also warns ahead still counts as a repeat, and the field it is written on is the
/// field the menu writes.
///
/// `Repetition::parse` refuses a `/…` token; reading that refusal as "no repeater" fell through to
/// the empty scheduled field, so "no repeat" cleared nothing while the deadline kept advancing,
/// and picking a rhythm would have left the task with two repeaters.
#[gpui::test]
fn a_repeater_that_warns_ahead_owns_the_field_it_is_written_on(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source = concat!(
        "- TODO warns ahead\n",
        "  SCHEDULED: <2026-12-06 Sun>\n",
        "  DEADLINE: <2026-12-07 Mon .+1w/2d>\n",
    );
    let (graph, view, mut window) = open_graph_sized(cx, source, 1120., 740.);
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();

    // The row shows the rhythm even though the token carries a warning the parts exclude.
    let id = view.read_with(&window, |app, _| app.tasks[0].id().clone());
    let resolved = view.read_with(&window, |app, _| {
        let task = app.tasks.iter().find(|task| task.id() == &id).unwrap();
        crate::ui::components::task::repeat_target(task)
    });
    assert_eq!(
        resolved.0,
        PlanningKind::Deadline,
        "the deadline holds the repeater, so an edit goes there"
    );

    // Clearing through the field's own menu empties the deadline and leaves the schedule alone.
    let field = window
        .debug_bounds("repeat-field")
        .expect("the repeat field");
    window.simulate_click(field.center(), Modifiers::default());
    window.run_until_parked();
    let none = window.debug_bounds("repeat-none").expect("the way out");
    window.simulate_click(none.center(), Modifiers::default());
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace(" .+1w/2d", ""),
        "clearing takes the deadline's whole token, warning included"
    );
}

#[gpui::test]
fn a_started_parent_shows_the_subtasks_only_its_own_row_lists(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;
    use logseq_graph::domain::TaskMarker;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- TODO Parent\n  - TODO Child\n    - Child note\n  - Parent note\n",
    );
    let rows = |app: &TodoApp| {
        app.entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .map(|index| app.tasks[index].title.clone())
            .collect::<Vec<_>>()
    };
    let previews = |app: &TodoApp, parent: usize| {
        let rows = app
            .entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .collect::<Vec<_>>();
        let mut previews = logseq_todo::presentation::row_previews(&app.tasks, &rows);
        previews
            .remove(&parent)
            .map(|lines| {
                lines
                    .into_iter()
                    .map(|line| (line.text, line.level, line.task))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    // In Anytime the parent and the child have rows of their own, so the parent previews only the
    // note beside them.
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Anytime, window, cx));
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(rows(app), ["Parent", "Child"]);
        assert_eq!(
            previews(app, 0)
                .into_iter()
                .map(|(text, level, _)| (text, level))
                .collect::<Vec<_>>(),
            [("Parent note".to_owned(), 1)]
        );
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.update_graph(Some((0, Change::Status(TaskMarker::Doing))), cx);
        });
    });
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Today, window, cx));
    });
    window.run_until_parked();

    // Starting the parent takes its row into Today, where the undated child has no row: its
    // bullet and the note under it ride along in the parent's preview instead of disappearing.
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(rows(app), ["Parent"]);
        assert_eq!(
            previews(app, 0)
                .into_iter()
                .map(|(text, level, _)| (text, level))
                .collect::<Vec<_>>(),
            [
                ("Child".to_owned(), 1),
                ("Child note".to_owned(), 2),
                ("Parent note".to_owned(), 1),
            ]
        );
    });
    assert!(window.debug_bounds("task-children").is_some());
    assert!(window.debug_bounds("task-child-0").is_some());
    assert!(window.debug_bounds("task-child-1").is_some());
    assert!(window.debug_bounds("task-child-2").is_some());
    assert!(window.debug_bounds("task-row-1").is_none());

    // A previewed subtask is the same bullet as a note, one marker richer: both lines share the
    // row's indent, and the circle stays inside its own bullet instead of overflowing it.
    let (task_line, nested_note, own_note, circle) = (
        window.debug_bounds("task-child-0").unwrap(),
        window.debug_bounds("task-child-1").unwrap(),
        window.debug_bounds("task-child-2").unwrap(),
        window.debug_bounds("task-child-complete-0").unwrap(),
    );
    assert_eq!(
        task_line.left(),
        own_note.left(),
        "the subtask and the note beside it are the same bullet: {task_line:?} {own_note:?}"
    );
    assert_eq!(
        nested_note.left() - task_line.left(),
        px(26.),
        "a note under the subtask steps in one outline level: {task_line:?} {nested_note:?}"
    );
    assert!(
        circle.left() >= task_line.left()
            && circle.right() <= task_line.right()
            && circle.top() >= task_line.top()
            && circle.bottom() <= task_line.bottom(),
        "the circle sits inside the preview bullet: {circle:?} in {task_line:?}"
    );

    // The previewed subtask keeps the row's controls: its title opens it ...
    let child = window.debug_bounds("task-child-0").unwrap();
    window.simulate_click(child.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let task = &app.editor.as_ref().expect("the subtask opens").task;
        assert_eq!(app.tasks[app.task_index(task).unwrap()].title, "Child");
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    // ... and its circle completes it without leaving Today.
    let circle = window.debug_bounds("task-child-complete-0").unwrap();
    window.simulate_click(circle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(rows(app), ["Parent"]);
        assert_eq!(
            app.tasks
                .iter()
                .find(|task| task.title == "Child")
                .map(|task| task.status),
            Some(TaskMarker::Done)
        );
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("- DONE Child"),
        "the preview's circle writes the subtask's status back to the graph"
    );
}

#[gpui::test]
fn row_action_shortcuts_open_pickers_on_the_selected_row(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING First\n- DOING Second\n");

    // No row selected: a row-action key does nothing.
    window.simulate_keystrokes("s");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.selected.is_none());
        assert!(app.row_picker.is_none());
    });

    // Select the second row and open its full status menu with `s`.
    window.simulate_keystrokes("j j s");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none(), "the picker does not open details");
        let second = app
            .tasks
            .iter()
            .find(|task| task.title == "Second")
            .unwrap();
        assert_eq!(
            app.row_picker.as_ref(),
            Some(&(
                second.id().clone(),
                RowPickerOpen {
                    picker: RowPicker::Status,
                    calendar: false,
                }
            ))
        );
    });
    assert!(window.debug_bounds("task-picker-surface").is_some());

    // Escape closes it without changing the graph; the row keeps its status.
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.row_picker.is_none());
        assert!(app.editor.is_none());
    });
    assert!(
        !std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("DONE")
    );

    // The picker opens on the current status (DOING); three steps reach DONE.
    window.simulate_keystrokes("s");
    window.run_until_parked();
    window.simulate_keystrokes("down down down enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("- DONE Second"), "{page}");
    assert!(page.contains("- DOING First"), "{page}");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none());
        assert!(app.row_picker.is_none());
    });
}

#[gpui::test]
fn priority_shortcut_opens_the_picker_on_the_selected_row(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Plain\n");
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.row_picker.as_ref().map(|(_, picker)| picker.picker),
            Some(RowPicker::Priority)
        );
    });
    assert!(window.debug_bounds("task-picker-surface").is_some());
    // No priority is the current choice; two steps down land on B.
    window.run_until_parked();
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("DOING [#B] Plain"), "{page}");
}

#[gpui::test]
fn date_shortcuts_open_the_date_pickers_on_the_selected_row(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Report\n");

    // `t` opens the scheduled picker anchored to the row's scheduled action.
    window.simulate_keystrokes("j t");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.row_picker.as_ref().map(|(_, picker)| picker.picker),
            Some(RowPicker::Scheduled)
        );
    });
    assert!(window.debug_bounds("row-planning-menu").is_some());
    // A task with no date starts on Today; Enter picks it.
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2026-12-01 Tue>"), "{page}");
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));

    // `u` opens the deadline picker on Today; Down moves to Tomorrow and Enter takes it.
    window.simulate_keystrokes("u");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.row_picker.as_ref().map(|(_, picker)| picker.picker),
            Some(RowPicker::Deadline)
        );
    });
    assert!(window.debug_bounds("row-planning-menu").is_some());
    window.simulate_keystrokes("down enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("DEADLINE: <2026-12-02 Wed>"), "{page}");
    window.update(|_, cx| assert!(view.read(cx).editor.is_none()));
}

#[gpui::test]
fn filtered_rows_keep_their_action_keys_on_the_selected_row(cx: &mut gpui::TestAppContext) {
    let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING Alpha\n- DOING Beta\n");
    window.simulate_keystrokes("/ a");
    window.run_until_parked();
    window.simulate_keystrokes("down");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.selected.is_some());
        assert!(app.focus.is_focused(window));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "a");
    });

    // With a row selected, `p` opens its priority picker instead of typing into
    // the active filter.
    window.simulate_keystrokes("p");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.row_picker.as_ref().map(|(_, picker)| picker.picker),
            Some(RowPicker::Priority)
        );
        assert!(!app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "a");
    });
    assert!(window.debug_bounds("task-picker-surface").is_some());
}

#[gpui::test]
fn right_click_opens_the_row_context_menu_for_that_row(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton};

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING First\n- DOING Second\n");
    let draw = |window: &mut gpui::VisualTestContext| {
        window.update(|window, cx| window.draw(cx).clear(cx));
    };
    let second = window.debug_bounds("task-row-1").unwrap();
    window.simulate_mouse_down(second.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none(), "right click does not open details");
        let task = app
            .tasks
            .iter()
            .find(|task| task.title == "Second")
            .unwrap();
        assert_eq!(app.selected.as_ref(), Some(task.id()));
        assert!(app.row_picker.is_none());
    });

    // Status is the first menu item; the default LATER/NOW workflow lists the
    // current DOING first and NOW third.
    window.simulate_keystrokes("down right");
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("- NOW Second"), "{page}");
    assert!(page.contains("- DOING First"), "{page}");

    // A second right click reaches the scheduled date submenu: Status, Priority,
    // Scheduled, then Today as its first choice.
    let second = window
        .debug_bounds("task-row-1")
        .expect("the row stays in Today");
    window.simulate_mouse_down(second.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down down right");
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2026-12-01 Tue>"), "{page}");

    // "Pick date…" opens the calendar in one step, at the current date.
    let second = window.debug_bounds("task-row-1").unwrap();
    window.simulate_mouse_down(second.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down down right");
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.row_picker.as_ref().map(|(_, picker)| picker.picker),
            Some(RowPicker::Scheduled)
        );
        assert!(
            app.row_picker
                .as_ref()
                .is_some_and(|(_, picker)| picker.calendar),
            "Pick date opens the calendar directly"
        );
        assert!(app.editor.is_none());
    });
    assert!(window.debug_bounds("task-planning-calendar").is_some());
    window.simulate_keystrokes("right right enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("SCHEDULED: <2026-12-03 Thu>"), "{page}");
    window.update(|_, cx| assert!(view.read(cx).editor.is_none()));
}

#[gpui::test]
fn row_action_keys_need_a_visible_selection(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING First\n- DOING Second\n");
    let source = std::fs::read_to_string(page_path(&graph)).unwrap();
    for key in ["s", "p", "t", "u"] {
        window.simulate_keystrokes(key);
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(app.row_picker.is_none(), "{key} with no selection");
            assert!(app.selected.is_none(), "{key} selected a row");
            assert!(app.editor.is_none(), "{key} opened the editor");
        });
    }
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
}

#[gpui::test]
fn row_action_keys_stop_when_the_selected_row_leaves_the_view(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let executor = cx.executor();
    let (_tmp, view, mut window) = open_rooted_graph(cx, "- TODO Alpha\n- TODO Beta\n");
    // Anytime lists active tasks only, so completing a row takes it out of the view.
    window.simulate_keystrokes("3");
    window.run_until_parked();
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("x");
    window.run_until_parked();
    executor.advance_clock(std::time::Duration::from_secs(2));
    executor.run_until_parked();
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|_, cx| {
        let app = view.read(cx);
        let alpha = app.tasks.iter().find(|task| task.title == "Alpha").unwrap();
        assert_eq!(alpha.status, TaskMarker::Done);
        assert_eq!(
            app.selected.as_ref(),
            Some(alpha.id()),
            "the old selection id is kept after the row leaves"
        );
        assert!(
            !app.entries
                .iter()
                .any(|entry| entry.task_index() == Some(0)),
            "the completed row is no longer painted in Anytime"
        );
    });
    for key in ["s", "p", "t", "u"] {
        window.simulate_keystrokes(key);
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(
                app.row_picker.is_none(),
                "{key} acted on a selected row that left the view"
            );
            assert!(app.editor.is_none());
        });
    }
}

#[gpui::test]
fn row_action_keys_wait_for_the_list_to_hold_the_keyboard(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    // Search box has focus: `s` types into the query instead of opening a picker.
    {
        let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING One\n");
        window.simulate_keystrokes("j");
        window.update(|window, cx| {
            view.update(cx, |app, cx| app.focus_search(window, cx));
        });
        window.run_until_parked();
        window.simulate_keystrokes("s");
        window.run_until_parked();
        window.update(|window, cx| {
            let app = view.read(cx);
            assert!(app.search_focused(window, cx));
            assert!(app.row_picker.is_none());
            assert_eq!(app.filters.input.read(cx).value().as_ref(), "s");
            assert!(app.editor.is_none());
        });
    }

    // A page replaces the list: row actions do nothing.
    {
        let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING One\n");
        window.simulate_keystrokes("j");
        window.update(|window, cx| view.update(cx, |app, cx| app.open_settings(window, cx)));
        window.run_until_parked();
        window.simulate_keystrokes("p");
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(matches!(app.surface, Some(Surface::Settings)));
            assert!(app.row_picker.is_none());
            assert!(app.editor.is_none());
        });
    }

    // Wide side pane and full-page Zoom both keep row actions off while the Zoom is open.
    {
        let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING One\n");
        window.simulate_resize(size(px(1280.), px(800.)));
        window.run_until_parked();
        window.simulate_keystrokes("j e");
        window.run_until_parked();
        window.update(|window, cx| {
            let app = view.read(cx);
            assert!(app.editor.is_some());
            assert!(app.zoom_in_pane(window));
        });
        window.simulate_keystrokes("p");
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(app.row_picker.is_none());
            assert!(app.editor.is_some());
        });
        window.simulate_keystrokes("escape");
        window.run_until_parked();
        window.simulate_resize(size(px(700.), px(600.)));
        window.run_until_parked();
        window.simulate_keystrokes("j e");
        window.run_until_parked();
        window.update(|window, cx| {
            let app = view.read(cx);
            assert!(app.editor.is_some());
            assert!(!app.zoom_in_pane(window));
        });
        window.simulate_keystrokes("s");
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            assert!(app.row_picker.is_none());
            assert!(app.editor.is_some());
        });
    }
}

#[gpui::test]
fn busy_rows_refuse_row_actions_and_disable_context_menu_edits(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton};

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Busy\n");
    let draw = |window: &mut gpui::VisualTestContext| {
        window.update(|window, cx| window.draw(cx).clear(cx));
    };
    window.simulate_keystrokes("j");
    let source = std::fs::read_to_string(page_path(&graph)).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.in_flight = true;
            cx.notify();
        });
    });
    window.run_until_parked();
    draw(&mut window);
    for key in ["s", "p", "t", "u"] {
        window.simulate_keystrokes(key);
        window.run_until_parked();
        window.update(|_, cx| {
            assert!(
                view.read(cx).row_picker.is_none(),
                "{key} acted on a busy row"
            );
        });
    }
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);

    let row = window.debug_bounds("task-row-0").unwrap();
    window.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    let items = window.update(|window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .filter(|element| element.role() == Some(gpui::Role::MenuItem))
            .filter_map(|element| element.label().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    assert!(
        !items.is_empty(),
        "busy row still offers Edit and Open in Logseq"
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    draw(&mut window);
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(
            app.focus.is_focused(window),
            "Escape returns focus to the list"
        );
        assert!(app.row_picker.is_none());
        assert!(app.editor.is_none());
    });
    let items: Vec<String> = window.update(|window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .filter(|element| element.role() == Some(gpui::Role::MenuItem))
            .filter_map(|element| element.label().map(str::to_owned))
            .collect()
    });
    assert!(items.is_empty(), "menu items after Escape: {items:?}");

    // Arrow navigation skips every disabled editing item: the only clickable rows are Edit and
    // Open in Logseq, so three steps from the top wrap back to Edit, whose busy no-op queues no
    // edit. If Status/Complete were still reachable, Enter would queue a change.
    let row = window.debug_bounds("task-row-0").unwrap();
    window.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down down enter");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.pending.is_empty(),
            "a disabled menu item queued an edit"
        );
        assert_eq!(app.tasks[0].status, logseq_graph::domain::TaskMarker::Doing);
        assert!(app.editor.is_none());
        assert!(app.row_picker.is_none());
    });
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.in_flight = false;
            app.selected = Some(app.tasks[0].id().clone());
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("p");
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            view.read(cx).row_picker.as_ref().map(|(_, p)| p.picker),
            Some(RowPicker::Priority)
        );
    });
}

#[gpui::test]
fn right_click_on_a_preview_child_does_not_act_on_its_parent(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton};

    let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING Parent\n  - Parent note\n");
    let draw = |window: &mut gpui::VisualTestContext| {
        window.update(|window, cx| window.draw(cx).clear(cx));
    };
    let note = window
        .debug_bounds("task-child-0")
        .expect("the nested note previews under the parent");
    window.simulate_mouse_down(note.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.selected.is_none(),
            "a right click on a preview bullet must not select the parent row"
        );
        assert!(app.row_picker.is_none());
        assert!(app.editor.is_none());
    });
    let labels: Vec<String> = window.update(|window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .filter(|element| element.role() == Some(gpui::Role::MenuItem))
            .filter_map(|element| element.label().map(str::to_owned))
            .collect()
    });
    assert!(
        labels.is_empty(),
        "preview right-click opened menu: {labels:?}"
    );
}

#[gpui::test]
fn row_status_pill_keeps_its_quick_toggle(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;
    use logseq_graph::domain::TaskMarker;

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Toggle\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.workflow = crate::ui::workflow::Workflow::Todo;
            cx.notify();
        });
    });
    window.run_until_parked();
    let pill = window.debug_bounds("task-status-pill").unwrap();
    window.simulate_click(pill.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[0].status, TaskMarker::Todo);
        assert!(
            app.row_picker.is_none(),
            "quick toggle does not open the menu"
        );
        assert!(app.editor.is_none());
    });
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("- TODO Toggle"), "{page}");

    // The other direction, in a view that shows TODO rows.
    let (_tmp, view, mut window) = open_rooted_graph(cx, "- TODO Toggle\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.workflow = crate::ui::workflow::Workflow::Todo;
            cx.notify();
        });
    });
    window.simulate_keystrokes("3");
    window.run_until_parked();
    let pill = window.debug_bounds("task-status-pill").unwrap();
    window.simulate_click(pill.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[0].status, TaskMarker::Doing);
        assert!(
            app.row_picker.is_none(),
            "quick toggle does not open the menu"
        );
        assert!(app.editor.is_none());
    });
}

#[gpui::test]
fn priority_and_status_pickers_reset_their_cursor_on_keyboard_reopen(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Report\n");
    // Priority: step from None onto A, close without choosing, reopen and Enter on the task's
    // own priority (None), so no priority is added.
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    window.simulate_keystrokes("down");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));
    window.simulate_keystrokes("p");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(!page.contains("[#"), "stale priority cursor: {page}");

    // Status: step from DOING onto Later, close without choosing, reopen and Enter keeps DOING.
    window.simulate_keystrokes("s");
    window.run_until_parked();
    window.simulate_keystrokes("down");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));
    window.simulate_keystrokes("s");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.contains("- DOING Report"),
        "stale status cursor: {page}"
    );
}

#[gpui::test]
fn date_pickers_reset_after_closing_a_preset_or_the_calendar(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton};

    let (graph, view, mut window) =
        open_rooted_graph(cx, "- DOING Report\n  SCHEDULED: <2026-12-01 Tue>\n");
    let draw = |window: &mut gpui::VisualTestContext| {
        window.update(|window, cx| window.draw(cx).clear(cx));
    };
    window.simulate_keystrokes("j t");
    window.run_until_parked();
    // Move off the current choice (Today) onto Tomorrow, then close without choosing.
    window.simulate_keystrokes("down");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));
    // Reopening starts on Today, so Enter leaves the date alone.
    window.simulate_keystrokes("t");
    window.run_until_parked();
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("SCHEDULED: <2026-12-01 Tue>")
    );

    // Open the calendar from the picker, move the day, then close the whole popover.
    window.simulate_keystrokes("t");
    window.run_until_parked();
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    assert!(window.debug_bounds("task-planning-calendar").is_some());
    window.simulate_keystrokes("right");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));
    // Reopening `t` shows the preset list again, not the stale calendar.
    window.simulate_keystrokes("t");
    window.run_until_parked();
    assert!(window.debug_bounds("row-planning-menu").is_some());
    assert!(window.debug_bounds("task-planning-calendar").is_none());
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    // The context menu's one-step calendar also starts at the task's current date, not the day
    // the closed calendar had moved to.
    let row = window.debug_bounds("task-row-0").unwrap();
    window.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down down right");
    window.run_until_parked();
    draw(&mut window);
    window.simulate_keystrokes("down down enter");
    window.run_until_parked();
    assert!(window.debug_bounds("task-planning-calendar").is_some());
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.contains("SCHEDULED: <2026-12-01 Tue>"),
        "the reopened calendar picked the stale day: {page}"
    );
}

fn silent_watch(
    _: &std::path::Path,
) -> notify::Result<(crate::ui::watch::Watch, crate::ui::watch::Events)> {
    let (_send, events) = async_channel::unbounded();
    Ok((crate::ui::watch::Watch::stub(), events))
}

#[gpui::test]
fn pickers_clear_on_view_filter_graph_and_selection_changes(cx: &mut gpui::TestAppContext) {
    use crate::ui::view_actions::ViewAction;

    let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING One\n- DOING Two\n");
    // View switch.
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).row_picker.is_some()));
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Anytime, window, cx));
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.row_picker.is_none());
        assert!(app.selected.is_none());
    });

    // Back to Today: filter change.
    window.simulate_keystrokes("1");
    window.run_until_parked();
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).row_picker.is_some()));
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.set_search("o", cx));
    });
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.row_picker.is_none());
        assert!(app.selected.is_none());
        assert!(app.filters.is_active());
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.set_search("", cx));
    });
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Today, window, cx));
    });
    window.run_until_parked();

    // Selection move.
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).row_picker.is_some()));
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.step_selection("j", cx);
        });
    });
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));

    // Stale close from an older picker must not close a newer picker.
    let (id, actions) = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            (app.tasks[0].id().clone(), app.view_actions(cx))
        })
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.row_picker = Some((
                id.clone(),
                RowPickerOpen {
                    picker: RowPicker::Priority,
                    calendar: false,
                },
            ));
            cx.notify();
        });
    });
    window.update(|window, cx| {
        actions.emit(
            ViewAction::CloseRowPicker(id.clone(), RowPicker::Status),
            window,
            cx,
        );
    });
    window.update(|_, cx| {
        assert_eq!(
            view.read(cx)
                .row_picker
                .as_ref()
                .map(|(_, picker)| picker.picker),
            Some(RowPicker::Priority)
        );
    });
    window.update(|window, cx| {
        actions.emit(
            ViewAction::CloseRowPicker(id, RowPicker::Priority),
            window,
            cx,
        );
    });
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));

    // Graph switch clears the picker as well.
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).row_picker.is_some()));
    let (other_graph, other_store) = graph("- DOING Other\n");
    drop(other_store);
    let other_root = graph_root(&other_graph);
    window.update(|_, cx| view.update(cx, |app, _| app.watch = silent_watch));
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.open(other_root, window, cx));
    });
    window.update(|_, cx| assert!(view.read(cx).row_picker.is_none()));
    window.run_until_parked();
}

#[gpui::test]
fn filtered_row_actions_are_consistent_and_shifted_keys_still_type(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_rooted_graph(cx, "- DOING Alpha report\n- DOING Beta report\n");
    // A selected filtered row answers `x`: it completes instead of refining the query.
    window.simulate_keystrokes("/ r e p o r t");
    window.run_until_parked();
    window.simulate_keystrokes("down");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.selected.is_some());
        assert!(app.focus.is_focused(window));
    });
    window.simulate_keystrokes("x");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(!app.search_focused(window, cx));
        assert_eq!(app.filters.input.read(cx).value().as_ref(), "report");
    });
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("- DONE Alpha report"), "{page}");

    // Shifted row keys are typing, not row actions, even while a filtered row is selected.
    for (keys, letter) in [
        ("shift-s->S", "S"),
        ("shift-p->P", "P"),
        ("shift-t->T", "T"),
        ("shift-u->U", "U"),
    ] {
        window.simulate_keystrokes("escape");
        window.simulate_keystrokes("escape");
        window.simulate_keystrokes("/ r e p o r t");
        window.run_until_parked();
        window.simulate_keystrokes("down");
        window.simulate_keystrokes(keys);
        window.run_until_parked();
        window.update(|window, cx| {
            let app = view.read(cx);
            assert!(
                app.search_focused(window, cx),
                "shifted {letter} should return to the search box"
            );
            assert_eq!(
                app.filters.input.read(cx).value().as_ref(),
                format!("report{letter}")
            );
            assert!(app.row_picker.is_none(), "shifted {letter} opened a picker");
        });
    }
}

#[gpui::test]
fn jump_and_title_edit_remap_an_open_picker_to_the_new_id(cx: &mut gpui::TestAppContext) {
    // Jump to source assigns an id to an idless block.
    {
        let (_graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");
        window.simulate_keystrokes("j p");
        window.run_until_parked();
        let original = window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let id = app.tasks[0].id().clone();
                assert!(app.row_picker.is_some());
                app.jump_to_source(id.clone(), cx);
                id
            })
        });
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            let task = &app.tasks[0];
            assert_ne!(task.id(), &original);
            assert_eq!(
                app.row_picker
                    .as_ref()
                    .map(|(id, picker)| (id.clone(), picker.picker)),
                Some((task.id().clone(), RowPicker::Priority))
            );
        });
    }

    // Editing an idless task's title also gives it a new id.
    {
        let (_graph, view, mut window) = open_rooted_graph(cx, "- DOING alpha\n");
        window.simulate_keystrokes("j p");
        window.run_until_parked();
        let original = window.update(|_, cx| {
            view.update(cx, |app, cx| {
                let id = app.tasks[0].id().clone();
                app.queue_edit(id.clone(), Change::Title("beta".into()), cx);
                id
            })
        });
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            let task = &app.tasks[0];
            assert_ne!(task.id(), &original);
            assert_eq!(task.title, "beta");
            assert_eq!(
                app.row_picker
                    .as_ref()
                    .map(|(id, picker)| (id.clone(), picker.picker)),
                Some((task.id().clone(), RowPicker::Priority))
            );
        });
    }
}

#[gpui::test]
fn external_refresh_clears_a_picker_whose_task_left_the_list(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING First\n- DOING Second\n");
    window.simulate_keystrokes("j j p");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).row_picker.is_some()));
    refresh(&graph, "- DOING First\n", &view, &mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.row_picker.is_none(),
            "a picker whose task disappeared stayed open"
        );
    });
}

#[gpui::test]
fn an_edit_that_moves_the_task_out_of_view_clears_its_picker(cx: &mut gpui::TestAppContext) {
    use logseq_graph::domain::TaskMarker;

    let (_tmp, view, mut window) = open_rooted_graph(cx, "- DOING Leaves\n");
    window.simulate_keystrokes("j p");
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let id = app.tasks[0].id().clone();
            app.queue_edit(id, Change::Status(TaskMarker::Later), cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[0].status, TaskMarker::Later);
        assert!(
            app.row_picker.is_none(),
            "a picker stayed open after its row left Today"
        );
    });
}
