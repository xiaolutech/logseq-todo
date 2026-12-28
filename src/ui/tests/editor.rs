//! The editor: staying bound to its task and keeping an unsaved draft across a refresh.

use super::*;

#[gpui::test]
fn folding_a_completed_subtask_preserves_its_local_completion_history(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;
    use logseq_graph::domain::TaskMarker;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - DOING Child\n    SCHEDULED: <2026-12-01 Tue>\n    - Leaf\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let index = app
                .tasks
                .iter()
                .position(|task| task.title == "Child")
                .unwrap();
            app.update_graph(Some((index, Change::Status(TaskMarker::Done))), cx);
        });
    });
    window.run_until_parked();
    let completed_at = window.update(|_, cx| {
        let app = view.read(cx);
        let child = app.tasks.iter().find(|task| task.title == "Child").unwrap();
        assert!(child.logbook_time().is_none());
        app.activity.time(child).unwrap()
    });
    let toggle = window.debug_bounds("toggle-outline").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.error.is_none(), "{:?}", app.error);
        let child = app.tasks.iter().find(|task| task.title == "Child").unwrap();
        assert!(child.fold().collapsed());
        assert_eq!(app.activity.time(child), Some(completed_at));
    });
}

#[gpui::test]
fn zoom_outline_steps_in_like_the_list(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - First note\n    - A detail\n  - Second note\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let first = window.debug_bounds("outline-row-0").unwrap();
    let nested = window.debug_bounds("outline-row-1").unwrap();
    assert_eq!(
        nested.left() - first.left(),
        px(26.),
        "the zoom outline steps in by the bullet's 26px: {first:?} -> {nested:?}"
    );
}

#[gpui::test]
fn zoom_notes_fold_but_offer_no_detail_of_their_own(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, mut window) =
        open_rooted_graph(cx, "- DOING Parent\n  - A note\n    - A detail\n");
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    assert!(
        window.debug_bounds("toggle-outline").is_some(),
        "a note with a child folds in place: the graph owns its fold"
    );
    assert!(
        window.debug_bounds("open-task").is_none(),
        "a note has no zoom page of its own, so it gets no open control"
    );
}

#[gpui::test]
fn zoom_task_rows_still_enter_their_own_detail(cx: &mut gpui::TestAppContext) {
    let (_graph, _view, mut window) = open_rooted_graph(cx, "- DOING Parent\n  - DOING Child\n");
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    assert!(
        window.debug_bounds("open-task").is_some(),
        "a nested task keeps the way into its own zoom"
    );
}

#[gpui::test]
fn blank_outline_branches_keep_their_own_fold_controls(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source = "- DOING Parent\n  - Previous note\n  -\n    - Child note\n  - Last note\n";
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let toggle = window.debug_bounds("toggle-outline").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.error.is_none(), "{:?}", app.error);
        let parent = app
            .tasks
            .iter()
            .find(|task| task.title == "Parent")
            .unwrap();
        assert_eq!(parent.outline()[1].bullet().text(), "");
        assert!(!parent.outline()[0].fold().collapsed());
        assert!(parent.outline()[1].fold().collapsed());
    });
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        source.replace("  -\n", "  -\n   collapsed:: true\n")
    );
}
use gpui::Modifiers;

#[gpui::test]
fn zoom_folds_persist_for_tasks_and_notes_without_changing_list_folds(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - Notes\n    - Leaf\n  - DOING Child\n    - DOING Grandchild\n  - Last note\n",
    );
    let child_toggle = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"toggle-subtasks".into())[1].bounds()
    });
    window.simulate_click(child_toggle.center(), Modifiers::default());
    window.run_until_parked();
    let parent_open = window.update(|window, _| {
        gpui_base::test_support::find_all(window, &[], &"open-task".into())[0].bounds()
    });
    window.simulate_click(parent_open.center(), Modifiers::default());
    window.run_until_parked();
    let height = |window: &mut gpui::VisualTestContext| {
        window
            .debug_bounds("task-outline")
            .map(|bounds| bounds.size.height)
    };
    let mut previous = height(&mut window).unwrap();
    for index in [0, 1] {
        let toggle = window.update(|window, _| {
            gpui_base::test_support::find_all(window, &[], &"toggle-outline".into())[index].bounds()
        });
        window.simulate_click(toggle.center(), Modifiers::default());
        window.run_until_parked();
        let current = height(&mut window).unwrap();
        assert!(
            current < previous,
            "folding hides descendants: {current:?} < {previous:?}"
        );
        previous = current;
    }
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("  - Notes\n    collapsed:: true\n"), "{page}");
    assert!(
        page.contains("  - DOING Child\n    collapsed:: true\n"),
        "{page}"
    );
    window.simulate_keystrokes("escape e");
    window.run_until_parked();
    assert_eq!(height(&mut window), Some(previous));
    let root_toggle = window.debug_bounds("toggle-root-outline").unwrap();
    window.simulate_click(root_toggle.center(), Modifiers::default());
    window.run_until_parked();
    assert_eq!(height(&mut window), None);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let child = app.tasks.iter().find(|task| task.title == "Child").unwrap();
        assert_eq!(app.list_expansion.get(child.id()), Some(&true));
        let titles: Vec<_> = app
            .entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .map(|index| app.tasks[index].title.as_str())
            .collect();
        assert_eq!(titles, ["Parent", "Child", "Grandchild"]);
    });
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(height(&mut window), None);
    let root_toggle = window.debug_bounds("toggle-root-outline").unwrap();
    window.simulate_click(root_toggle.center(), Modifiers::default());
    window.run_until_parked();
    assert_eq!(height(&mut window), Some(previous));
}

#[gpui::test]
fn folding_zoom_keeps_an_unsaved_title_and_logseq_properties(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_rooted_graph(cx, "- DOING Parent\n  - Notes\n    - Leaf\n");
    window.simulate_keystrokes("j e");
    window.update(|window, cx| {
        let input = view.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_value("Renamed parent", window, cx);
        });
    });
    window.run_until_parked();
    let toggle = window.debug_bounds("toggle-root-outline").unwrap();
    window.simulate_click(toggle.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.starts_with("- DOING Renamed parent\n  collapsed:: true\n"),
        "{page}"
    );
    window.update(|_, cx| assert!(view.read(cx).error.is_none()));
}

#[gpui::test]
fn explicit_open_buttons_drill_through_nested_task_zoom(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let source: String = (0..12)
        .map(|level| format!("{}- DOING Level {level}\n", "  ".repeat(level)))
        .collect();
    let (_graph, view, mut window) = open_rooted_graph(cx, &source);
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    for level in 0..12 {
        let open = window.update(|window, _| {
            gpui_base::test_support::find_all(window, &[], &"open-task".into())
                .first()
                .expect("each task has a distinct Zoom affordance")
                .bounds()
        });
        window.simulate_click(open.center(), Modifiers::default());
        window.run_until_parked();
        window.update(|_, cx| {
            let app = view.read(cx);
            let selected = &app.editor.as_ref().unwrap().task;
            assert_eq!(
                app.tasks[app.task_index(selected).unwrap()].title,
                format!("Level {level}")
            );
        });
    }
    assert!(
        window.debug_bounds("open-task").is_none(),
        "leaf tasks have no further subtask Zoom"
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).editor.is_none()));
}

#[gpui::test]
fn narrow_zoom_scrolls_the_entire_outline(cx: &mut gpui::TestAppContext) {
    use gpui::{ScrollDelta, ScrollEvent, TouchPhase, point, size};

    let source = format!(
        "- DOING {}\n{}",
        "Review onboarding copy 中文检查 with accessibility notes ".repeat(4),
        (0..24)
            .map(|i| format!("  - Note {i}\n"))
            .collect::<String>()
    );
    let (_graph, _view, mut window) = open_rooted_graph(cx, &source);
    window.simulate_resize(size(px(860.), px(550.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let zoom = window.debug_bounds("task-zoom").unwrap();
    let before = window.debug_bounds("task-outline").unwrap();
    assert!(
        before.bottom() > zoom.bottom(),
        "the outline must exceed the viewport"
    );
    window.simulate_event(ScrollEvent {
        position: point(zoom.right() - px(50.), zoom.bottom() - px(30.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    window.run_until_parked();
    let after = window.debug_bounds("task-outline").unwrap();
    assert!(
        after.top() < before.top(),
        "wheel input must scroll zoom content: {before:?} -> {after:?}"
    );
}

#[gpui::test]
fn zoom_header_and_chips_stay_put_while_the_outline_scrolls(cx: &mut gpui::TestAppContext) {
    use gpui::{ScrollDelta, ScrollEvent, TouchPhase, point, size};

    let source = format!(
        "- DOING {}\n{}",
        "Review onboarding copy ".repeat(4),
        (0..24)
            .map(|i| format!("  - Note {i}\n"))
            .collect::<String>()
    );
    let (_graph, _view, mut window) = open_rooted_graph(cx, &source);
    window.simulate_resize(size(px(860.), px(550.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();

    let header = window
        .debug_bounds("task-header")
        .expect("fixed header is painted");
    let fields = window
        .debug_bounds("task-fields")
        .expect("field chips are painted");
    let zoom = window.debug_bounds("task-zoom").unwrap();
    let outline_before = window.debug_bounds("task-outline").unwrap();
    assert!(
        outline_before.bottom() > zoom.bottom(),
        "the outline must exceed the viewport"
    );

    window.simulate_event(ScrollEvent {
        position: point(zoom.right() - px(50.), zoom.bottom() - px(30.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    window.run_until_parked();

    let header_after = window.debug_bounds("task-header").unwrap();
    assert_eq!(
        (header_after.origin, header_after.size),
        (header.origin, header.size),
        "header must not scroll with the outline"
    );
    let fields_after = window.debug_bounds("task-fields").unwrap();
    assert_eq!(
        (fields_after.origin, fields_after.size),
        (fields.origin, fields.size),
        "field chips must not scroll with the outline"
    );
    let outline_after = window.debug_bounds("task-outline").unwrap();
    assert!(
        outline_after.top() < outline_before.top(),
        "the outline must scroll: {outline_before:?} -> {outline_after:?}"
    );
}

#[gpui::test]
fn long_zoom_titles_fit_before_receiving_focus(cx: &mut gpui::TestAppContext) {
    let source = format!(
        "- DOING {}\n",
        "Review onboarding copy 中文检查 with accessibility and localized privacy notes ".repeat(4)
    );
    let (_graph, view, mut window) = open_rooted_graph(cx, &source);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let input = window.update(|_, cx| view.read(cx).editor.as_ref().unwrap().input.clone());
    let before = window
        .debug_bounds("zoom-title-preview")
        .expect("the rendered title wraps before focus")
        .size
        .height;
    window.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
    window.run_until_parked();
    let after = window.update(|_, cx| input.read(cx).input_bounds().size.height);
    assert!(
        before >= px(64.),
        "initial wrapped title height: {before:?}"
    );
    assert_eq!(
        before, after,
        "focusing must not reveal clipped title lines"
    );
}

#[gpui::test]
fn zoom_hides_directive_source_until_title_is_focused(cx: &mut gpui::TestAppContext) {
    use gpui::Focusable;

    let source = "- DOING A title\n  Before\n  #+BEGIN_QUOTE\n  Body\n\n  More quote\n  #+END_QUOTE\n  After 正文\n";
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let title = window.debug_bounds("zoom-title-preview").unwrap();
    assert_eq!(title.size.height, px(32.));
    assert!(window.debug_bounds("zoom-title-editor").is_none());
    assert!(window.debug_bounds("directive-quote").is_some());
    let preview = window.debug_bounds("zoom-own-preview").unwrap();
    let quote = window.debug_bounds("directive-quote").unwrap();
    assert!(quote.top() > preview.top(), "prose before the quote");
    assert!(quote.bottom() < preview.bottom(), "prose after the quote");

    window.simulate_click(title.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-title-preview").is_none());
    assert!(window.debug_bounds("zoom-title-editor").is_some());
    window.update(|window, cx| {
        let app = view.read(cx);
        let input = app.editor.as_ref().unwrap().input.read(cx);
        assert!(input.focus_handle(cx).is_focused(window));
        assert_eq!(
            input.value().as_ref(),
            "A title\nBefore\n#+BEGIN_QUOTE\nBody\n\nMore quote\n#+END_QUOTE\nAfter 正文"
        );
        assert_eq!(input.cursor(), "A title".len());
        app.focus.clone().focus(window, cx);
    });
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-title-editor").is_none());
    assert!(window.debug_bounds("zoom-title-preview").is_some());
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
}

#[gpui::test]
fn zoom_clicking_the_title_keeps_typing_out_of_the_closing_directive(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::EntityInputHandler;

    let source = "- DOING 标题\n  #+BEGIN_QUOTE\n  Body\n  #+END_QUOTE\n";
    let (_graph, view, mut window) = open_rooted_graph(cx, source);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let title = window.debug_bounds("zoom-title-preview").unwrap();
    window.simulate_click(title.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            assert_eq!(input.cursor(), "标题".len());
            input.replace_text_in_range(None, " x", window, cx);
            assert_eq!(
                input.value().to_string(),
                "标题 x\n#+BEGIN_QUOTE\nBody\n#+END_QUOTE"
            );
        });
    });
    window.run_until_parked();
    window.update(|window, cx| view.read(cx).focus.clone().focus(window, cx));
    window.run_until_parked();
    assert!(window.debug_bounds("directive-quote").is_some());
}

#[gpui::test]
fn zoom_clicking_the_empty_title_keeps_typing_out_of_the_opening_directive(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::EntityInputHandler;

    let source = "- DOING #+BEGIN_QUOTE\n  Body\n  #+END_QUOTE\n";
    let (graph, view, mut window) = open_rooted_graph(cx, source);
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let title = window.debug_bounds("zoom-title-preview").unwrap();
    window.simulate_click(title.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            assert_eq!(input.cursor(), 0);
            input.replace_text_in_range(None, "A title", window, cx);
            assert_eq!(
                input.value().as_ref(),
                "A title\n#+BEGIN_QUOTE\nBody\n#+END_QUOTE"
            );
        });
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING A title\n  #+BEGIN_QUOTE\n  Body\n  #+END_QUOTE\n"
    );
}

#[gpui::test]
fn zoom_replaces_the_list_and_escape_saves_before_returning(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - Note before\n  - TODO Child\n    - Nested note\n",
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let zoom = window
        .debug_bounds("task-zoom")
        .expect("full-width zoom is painted");
    let width = window.update(|window, _| window.viewport_size().width);
    assert!(zoom.size.width > width - px(260.), "{zoom:?}");
    assert!(window.debug_bounds("task-outline").is_some());
    window.update(|window, cx| {
        let input = view.read(cx).editor.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| {
            input.set_value("Renamed parent", window, cx)
        });
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
    assert!(window.debug_bounds("task-zoom").is_none());
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("DOING Renamed parent"), "{page}");
    assert!(page.contains("    - Nested note"), "{page}");
}

#[gpui::test]
fn switching_views_from_zoom_saves_the_draft(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Parent\n");
    window.simulate_keystrokes("j e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor.as_ref().unwrap().input.update(cx, |input, cx| {
                input.set_value("Saved before switching", window, cx)
            });
            app.switch_view(View::Anytime, window, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(view.read(cx).view, View::Anytime);
        assert!(view.read(cx).editor.is_none());
    });
    assert!(
        std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("Saved before switching")
    );
}

#[gpui::test]
fn open_task_menu_items_follow_their_task_after_reorder(cx: &mut gpui::TestAppContext) {
    use super::super::components::task::{TaskAction, TaskRowEvent, task_menu_item};
    use gpui_component::menu::PopupMenuItem;
    use logseq_graph::domain::{Priority, TaskMarker};

    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(&mut window, &view);
    let items = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let edits = app
                .task_row_events(ids["alpha"].clone(), cx)
                .map(TaskRowEvent::Edit);
            [
                task_menu_item(
                    "CANCELED".into(),
                    false,
                    TaskAction::Status(TaskMarker::Canceled),
                    &edits,
                ),
                task_menu_item(
                    "A".into(),
                    false,
                    TaskAction::Priority(Some(Priority::A)),
                    &edits,
                ),
            ]
        })
    });
    refresh(&graph, &reordered_page(), &view, &mut window);
    for item in items {
        let PopupMenuItem::Item {
            handler: Some(handler),
            ..
        } = item
        else {
            panic!("expected a clickable menu item");
        };
        window.update(|window, cx| handler(&gpui::ClickEvent::default(), window, cx));
        window.run_until_parked();
    }
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("CANCELED [#A] alpha"), "{page}");
    assert!(page.contains("DOING gamma"), "{page}");
}

#[gpui::test]
fn task_menu_actions_are_scoped_to_the_graph_that_created_them(cx: &mut gpui::TestAppContext) {
    use super::super::components::task::{TaskAction, TaskRowEvent, task_menu_item};
    use gpui_component::menu::PopupMenuItem;
    use logseq_graph::domain::TaskMarker;

    let source = durable_page("alpha");
    let (previous, view, mut window) = open_graph(cx, &source);
    let id = ids_by_title(&mut window, &view)["alpha"].clone();
    let item = window.update(|_, cx| {
        view.update(cx, |app, cx| {
            task_menu_item(
                "CANCELED".into(),
                false,
                TaskAction::Status(TaskMarker::Canceled),
                &app.task_row_events(id.clone(), cx).map(TaskRowEvent::Edit),
            )
        })
    });
    let next_source = durable_page("another graph's task");
    let (next, mut store) = graph(&next_source);
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            // Seed the next session without starting native watchers on the test scheduler.
            app.graph_generation += 1;
            app.store = Some(store);
            app.tasks = tasks;
            app.root = Some(next.path().join("graph"));
            cx.notify();
        });
    });
    window.run_until_parked();
    assert_eq!(ids_by_title(&mut window, &view)["another graph's task"], id);
    let PopupMenuItem::Item {
        handler: Some(handler),
        ..
    } = item
    else {
        panic!("expected a clickable menu item");
    };
    window.update(|window, cx| handler(&gpui::ClickEvent::default(), window, cx));
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&next)).unwrap(),
        next_source
    );
    assert_eq!(
        std::fs::read_to_string(page_path(&previous)).unwrap(),
        source
    );
}

#[gpui::test]
fn the_editor_stays_bound_to_its_task_across_a_refresh(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    let ids = ids_by_title(&mut window, &view);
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
    refresh(&graph, &reordered_page(), &view, &mut window);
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
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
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
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    let (draft, rewritten) = window.update(|_, cx| {
        let app = view.read(cx);
        (
            app.recovered_drafts
                .first()
                .cloned()
                .expect("the draft is kept"),
            app.tasks
                .iter()
                .find(|task| task.title == "alpha rewritten")
                .map(|task| task.id().clone()),
        )
    });
    assert_eq!(draft.text, "unsaved draft");
    assert_eq!(Some(draft.task), rewritten);
    assert_eq!(draft.graph, graph_root(&graph));
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));
}

#[gpui::test]
fn any_failed_title_save_offers_to_copy_the_draft(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("   ", window, cx));
            assert!(app.save_editor(true, cx));
        });
    });
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        let draft = app.recovered_drafts.first().expect("the draft is kept");
        assert_eq!(draft.text, "   ");
        assert_eq!(&draft.task, app.tasks[0].id());
        assert_eq!(Some(draft.graph.as_path()), app.root.as_deref());
        assert!(app.editor.is_none());
        assert_eq!(
            app.error.as_deref(),
            Some(app.locale.text("error-invalid-title").as_str())
        );
        window.draw(cx).clear(cx);
        assert!(gpui_base::test_support::find(window, &[], &"copy-draft".into()).is_some());
        assert!(gpui_base::test_support::find(window, &[], &"open-draft-task".into()).is_some());
        assert!(gpui_base::test_support::find(window, &[], &"dismiss-draft".into()).is_some());
    });
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha")
    );
}

#[gpui::test]
fn a_rejected_title_save_does_not_retry_against_the_external_title(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
        });
    });
    let external = durable_page("alpha rewritten");
    std::fs::write(page_path(&graph), &external).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            assert!(app.save_editor(true, cx));
            // A second save event can arrive while the first is still running.
            app.save_editor(true, cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            // The blur callback uses the same save path.
            app.save_editor(true, cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        external
    );
    assert_eq!(
        window.update(|_, cx| view
            .read(cx)
            .recovered_drafts
            .first()
            .map(|draft| draft.text.clone())),
        Some("unsaved draft".to_owned())
    );
}

#[gpui::test]
fn switching_tasks_with_an_unsaved_title_saves_and_opens_the_clicked_task(
    cx: &mut gpui::TestAppContext,
) {
    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- TODO parent\n  SCHEDULED: <2026-12-01 Tue>\n  - TODO child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.run_until_parked();
    let child_id = window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let parent = app.tasks.iter().position(|t| t.title == "parent").unwrap();
            let child = app.tasks.iter().position(|t| t.title == "child").unwrap();
            let child_id = app.tasks[child].id().clone();
            app.show_editor(parent, window, cx);
            app.editor.as_ref().unwrap().input.update(cx, |input, cx| {
                input.set_value("parent renamed", window, cx)
            });
            app.show_editor(child, window, cx);
            child_id
        })
    });
    window.run_until_parked();
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let app = view.read(cx);
        assert!(app.tasks.iter().any(|t| t.title == "parent renamed"));
        assert_eq!(
            app.editor.as_ref().map(|editor| &editor.task),
            Some(&child_id)
        );
    });
}

#[gpui::test]
fn wide_zoom_opens_beside_the_list_and_task_ancestors_zoom_in(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - A note\n    - TODO Child\n      - Detail\n",
    );
    window.simulate_resize(gpui::size(px(1280.), px(800.)));
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let child = app
                .tasks
                .iter()
                .position(|task| task.title == "Child")
                .unwrap();
            app.show_editor(child, window, cx);
        });
    });
    window.run_until_parked();
    let list = window
        .debug_bounds("task-list-viewport")
        .expect("the list stays");
    let pane = window
        .debug_bounds("zoom-pane")
        .expect("the zoom opens in a pane");
    assert!(list.right() <= pane.left(), "{list:?} {pane:?}");
    assert!(window.debug_bounds("task-trail-page").is_some());
    let parent = window
        .debug_bounds("task-trail-task")
        .expect("the parent task is a crumb that zooms");
    window.simulate_click(parent.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let zoomed = &app.editor.as_ref().unwrap().task;
        assert_eq!(app.tasks[app.task_index(zoomed).unwrap()].title, "Parent");
        assert!(
            app.selected.is_none(),
            "a crumb does not move the list's selection"
        );
    });
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.selected.as_ref(),
            Some(&app.editor.as_ref().unwrap().task),
            "beside the list, the Zoom follows the list's selection"
        );
    });
    window.simulate_resize(gpui::size(
        crate::ui::theme::Tokens::ZOOM_PANE_MIN_WIDTH,
        px(800.),
    ));
    window.run_until_parked();
    let list = window.debug_bounds("task-list-viewport").unwrap();
    assert!(window.debug_bounds("zoom-pane").is_some());
    assert!(
        list.size.width >= crate::ui::theme::Tokens::ZOOM_LIST_MIN_WIDTH,
        "the list keeps room for its rows at the narrowest pane width: {list:?}"
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-pane").is_none());
    assert!(window.debug_bounds("task-list-viewport").is_none());
}

#[gpui::test]
fn zoom_outline_draft_editor_centres_the_bullet_on_its_first_line(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, _view, mut window) = open_rooted_graph(cx, "- DOING Parent\n");
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let add = window.debug_bounds("outline-add-block").unwrap();
    window.simulate_click(add.center(), Modifiers::default());
    window.run_until_parked();
    let editor = window
        .debug_bounds("outline-editor")
        .expect("the new block's editor is painted");
    let dot = window
        .debug_bounds("outline-note-dot")
        .expect("the new block's bullet is painted");
    assert_eq!(
        editor.size.height,
        px(22.),
        "the editor is one 22px line with no hidden vertical inset: {editor:?}"
    );
    assert!(
        (dot.center().y - editor.center().y).abs() <= px(1.),
        "the bullet sits on the text line's centre: dot={dot:?} editor={editor:?}"
    );
}

#[gpui::test]
fn zoom_outline_edits_blocks_in_place(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Parent\n  - First\n");
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let add = window.debug_bounds("outline-add-block").unwrap();
    window.simulate_click(add.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_input("Second");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.simulate_input("Third");
    window.simulate_keystrokes("tab");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING Parent\n  - First\n  - Second\n    - Third\n"
    );
    let first = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(first.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("First, edited", window, cx));
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    let third = window.debug_bounds("outline-row-2").unwrap();
    window.simulate_click(third.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("", window, cx));
    });
    window.simulate_keystrokes("backspace");
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING Parent\n  - First, edited\n  - Second\n"
    );
}

#[gpui::test]
fn a_refused_block_write_keeps_the_typed_text(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Parent\n  - First\n");
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let first = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(first.center(), Modifiers::default());
    window.run_until_parked();
    let draft = |window: &mut gpui::VisualTestContext| {
        window.update(|_, cx| {
            view.read(cx)
                .editor
                .as_ref()
                .unwrap()
                .block
                .as_ref()
                .map(|draft| draft.input.read(cx).value().to_string())
        })
    };
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("Mine", window, cx));
    });
    let outside = "- DOING Parent\n  - First, from Logseq\n";
    std::fs::write(page_path(&graph), outside).unwrap();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), outside);
    assert_eq!(
        draft(&mut window).as_deref(),
        Some("Mine"),
        "the draft reopens"
    );
    window.update(|_, cx| assert!(view.read(cx).error.is_some(), "the refusal is shown"));
}

#[gpui::test]
fn a_refused_subtask_title_is_offered_for_copying(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(cx, "- DOING Parent\n  - TODO Child\n");
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let child = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(child.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("Mine", window, cx));
    });
    let outside = "- DOING Parent\n  - TODO Child, from Logseq\n";
    std::fs::write(page_path(&graph), outside).unwrap();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), outside);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.recovered_drafts
                .first()
                .map(|draft| draft.text.as_str()),
            Some("Mine")
        );
        assert!(
            app.editor.as_ref().unwrap().block.is_none(),
            "no draft left to resubmit"
        );
    });
    let copy = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"copy-draft".into())
            .expect("the full-page Zoom offers the draft")
            .bounds()
            .center()
    });
    window.simulate_click(copy, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("Mine")
        );
        assert_eq!(
            view.read(cx)
                .recovered_drafts
                .first()
                .map(|draft| draft.text.as_str()),
            Some("Mine"),
            "copying leaves the draft in place"
        );
    });
    let dismiss = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"dismiss-draft".into())
            .expect("the draft can be dismissed")
            .bounds()
            .center()
    });
    window.simulate_click(dismiss, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| assert!(view.read(cx).recovered_drafts.is_empty()));
}

#[gpui::test]
fn a_recovered_draft_reopens_its_task_and_a_retry_save_clears_it(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);

    let draft = window
        .update(|_, cx| view.read(cx).recovered_drafts.first().cloned())
        .expect("the external rewrite keeps the draft");
    assert_eq!(draft.text, "alpha from the editor");
    assert_eq!(draft.graph, graph_root(&graph));
    assert!(window.update(|_, cx| view.read(cx).editor.is_none()));

    // The banner names what Logseq holds now and offers to reopen the conflicting task.
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(painted(&mut window, "open-draft-task"));
    assert!(
        window.debug_bounds("draft-current-title").is_some(),
        "the banner says what the task reads now"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        let index = app
            .shown_draft_task_index()
            .expect("the draft's task resolves in the open graph");
        assert_eq!(app.tasks[index].editable_text(), "alpha rewritten");
    });

    let open = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"open-draft-task".into())
            .expect("the banner offers reopening the task")
            .bounds()
            .center()
    });
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the conflicting task reopens");
        assert_eq!(editor.task, draft.task);
        assert_eq!(
            editor.input.read(cx).value().as_ref(),
            "alpha from the editor"
        );
        assert_eq!(
            app.recovered_drafts.first().map(|held| held.text.as_str()),
            Some("alpha from the editor"),
            "reopening leaves the draft in place"
        );
    });

    // Retrying the save against the current task lands the draft and drops it.
    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha from the editor")
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.recovered_drafts.is_empty(),
            "a landed retry clears the draft"
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn dismissing_a_reopened_draft_closes_the_zoom_without_saving(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    window.update(|window, cx| window.draw(cx).clear(cx));
    let open = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"open-draft-task".into())
            .unwrap()
            .bounds()
            .center()
    });
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();

    let dismiss = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"dismiss-draft".into())
            .expect("the reopened draft can be dismissed")
            .bounds()
            .center()
    });
    window.simulate_click(dismiss, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(app.editor.is_none(), "the dismissed draft's Zoom closes");
        assert!(app.error.is_none(), "{:?}", app.error);
    });
    assert!(!painted(&mut window, "dismiss-draft"));
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha rewritten"),
        "dismissing the draft never writes it over the outside change"
    );
}

#[gpui::test]
fn a_recovered_draft_is_copy_only_when_the_task_or_graph_is_gone(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor
                .input
                .update(cx, |input, cx| input.set_value("unsaved draft", window, cx));
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(painted(&mut window, "open-draft-task"));

    // Logseq deletes the task while the draft is held: only copying and dismissing remain.
    let without_alpha = concat!(
        "- DOING beta\n  id:: 62222222-2222-2222-2222-222222222222\n",
        "- DOING gamma\n  id:: 63333333-3333-3333-3333-333333333333\n",
    );
    refresh(&graph, without_alpha, &view, &mut window);
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!painted(&mut window, "open-draft-task"));
    assert!(painted(&mut window, "copy-draft"));
    assert!(painted(&mut window, "dismiss-draft"));

    // Another graph holds a task with the same durable id, but the draft belongs to this one.
    let (other, mut store) = super::graph(&durable_page("alpha"));
    let tasks = store.list(fixture_clock().date_naive(), false).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.graph_generation += 1;
            app.store = Some(store);
            app.tasks = tasks;
            app.root = Some(other.path().join("graph"));
            cx.notify();
        });
    });
    window.run_until_parked();
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!painted(&mut window, "open-draft-task"));
    let copy = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"copy-draft".into())
            .unwrap()
            .bounds()
            .center()
    });
    window.simulate_click(copy, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("unsaved draft")
        );
        assert_eq!(
            view.read(cx)
                .recovered_drafts
                .first()
                .map(|draft| draft.text.as_str()),
            Some("unsaved draft"),
            "the draft survives the graph switch"
        );
    });
}

#[gpui::test]
fn a_refused_subtask_title_draft_reopens_that_subtask(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        concat!(
            "- DOING Parent\n",
            "  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - TODO Child\n",
            "    id:: 22222222-2222-2222-2222-222222222222\n",
        ),
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let child = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(child.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("Mine", window, cx));
    });
    let outside = concat!(
        "- DOING Parent\n",
        "  id:: 11111111-1111-1111-1111-111111111111\n",
        "  - TODO Child, from Logseq\n",
        "    id:: 22222222-2222-2222-2222-222222222222\n",
    );
    std::fs::write(page_path(&graph), outside).unwrap();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), outside);
    window.update(|window, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.recovered_drafts
                .first()
                .map(|draft| draft.text.as_str()),
            Some("Mine")
        );
        assert!(app.editor.is_some(), "the Zoom stays on the parent");
        window.draw(cx).clear(cx);
    });
    assert!(painted(&mut window, "open-draft-task"));

    let open = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"open-draft-task".into())
            .expect("the refused subtask title can be reopened")
            .bounds()
            .center()
    });
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the subtask opens");
        assert_eq!(
            Some(&editor.task),
            app.recovered_drafts.first().map(|draft| &draft.task)
        );
        assert_eq!(editor.input.read(cx).value().as_ref(), "Mine");
        assert_eq!(app.recovered_drafts.len(), 1);
    });

    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
    });
    window.run_until_parked();
    let written = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(written.contains("TODO Mine"), "{written}");
    assert!(
        written.contains("22222222-2222-2222-2222-222222222222"),
        "{written}"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn a_refused_subtask_title_draft_reopens_after_the_parent_title_saves(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        concat!(
            "- DOING Parent\n",
            "  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - TODO Child\n",
            "    id:: 22222222-2222-2222-2222-222222222222\n",
        ),
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let child = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(child.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("Mine", window, cx));
    });
    let outside = concat!(
        "- DOING Parent\n",
        "  id:: 11111111-1111-1111-1111-111111111111\n",
        "  - TODO Child, from Logseq\n",
        "    id:: 22222222-2222-2222-2222-222222222222\n",
    );
    std::fs::write(page_path(&graph), outside).unwrap();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor.as_ref().unwrap().input.update(cx, |input, cx| {
                input.set_value("Parent renamed", window, cx)
            });
        });
    });

    // The parent's unsaved title is saved first; the draft's subtask opens when that lands.
    window.update(|window, cx| window.draw(cx).clear(cx));
    let open = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"open-draft-task".into())
            .expect("the refused subtask title can be reopened")
            .bounds()
            .center()
    });
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app
            .editor
            .as_ref()
            .expect("the subtask opens once the parent title lands");
        assert_eq!(
            Some(&editor.task),
            app.recovered_drafts.first().map(|draft| &draft.task)
        );
        assert_eq!(editor.input.read(cx).value().as_ref(), "Mine");
    });
    let written = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(written.contains("Parent renamed"), "{written}");
    assert!(written.contains("Child, from Logseq"), "{written}");
}

#[gpui::test]
fn dismissing_a_reopened_draft_while_its_retry_is_in_flight_lets_the_retry_land(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    window.update(|window, cx| window.draw(cx).clear(cx));
    let open = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"open-draft-task".into())
            .unwrap()
            .bounds()
            .center()
    });
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();

    // The retry is on its way when the reader dismisses the draft. Dismissing closes the Zoom
    // without saving, so no stale title is left behind for the retry to collide with.
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            assert!(app.save_editor(true, cx));
            app.dismiss_draft(window, cx);
        });
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha from the editor")
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(
            app.editor.is_none(),
            "the dismissed Zoom is closed instead of holding the pre-retry title"
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

/// Find the one control with this element id, whatever the views above it are called.
fn find_control(
    window: &mut gpui::VisualTestContext,
    id: &'static str,
) -> gpui_base::test_support::ElementSnapshot {
    window.update(|window, _| {
        let mut matches = gpui_base::test_support::try_find_all(window, &[], &id.into())
            .unwrap_or_else(|error| panic!("{error}"));
        matches.sort_unstable_by_key(|entry| (entry.bounds().origin.y, entry.bounds().origin.x));
        matches.pop().expect("the control is painted")
    })
}

/// Reopen the shown draft's task from its notice, the way a reader clicks the button.
fn reopen_from_notice(window: &mut gpui::VisualTestContext) {
    use gpui::Modifiers;

    window.update(|window, cx| window.draw(cx).clear(cx));
    let open = find_control(window, "open-draft-task").bounds().center();
    window.simulate_click(open, Modifiers::default());
    window.run_until_parked();
}

/// Click the shown draft's Dismiss button.
fn dismiss_from_notice(window: &mut gpui::VisualTestContext) {
    use gpui::Modifiers;

    let dismiss = find_control(window, "dismiss-draft").bounds().center();
    window.simulate_click(dismiss, Modifiers::default());
    window.run_until_parked();
}

#[gpui::test]
fn tabbing_out_of_a_reopened_draft_saves_nothing(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    reopen_from_notice(&mut window);

    // The seeded title is the field the reader types in; focus then leaves it, the way Tab or
    // a click toward the notice's buttons would take it.
    let title = window.update(|_, cx| view.read(cx).editor.as_ref().unwrap().input.clone());
    window.update(|window, cx| title.update(cx, |input, cx| input.focus(window, cx)));
    window.run_until_parked();
    window.update(|window, cx| {
        use gpui::Focusable as _;
        assert!(title.read(cx).focus_handle(cx).is_focused(window));
        view.update(cx, |app, cx| app.focus.focus(window, cx));
    });
    window.run_until_parked();
    window.update(|window, cx| {
        use gpui::Focusable as _;
        assert!(
            !title.read(cx).focus_handle(cx).is_focused(window),
            "the seeded title lost focus"
        );
        let app = view.read(cx);
        assert!(app.editor.is_some());
        assert_eq!(app.recovered_drafts.len(), 1);
    });
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha rewritten"),
        "leaving the seeded title must not write it"
    );

    dismiss_from_notice(&mut window);
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha rewritten"),
        "dismissing after the blur still leaves the Logseq title"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(app.editor.is_none());
    });
}

#[gpui::test]
fn a_failed_retry_replaces_its_draft_instead_of_appending_to_it(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    let alpha = window.update(|_, cx| {
        view.read(cx)
            .recovered_drafts
            .first()
            .expect("the draft is held")
            .task
            .clone()
    });

    // The retry meets a second external change and is refused again. The page changes under the
    // list without a refresh in between, the way Logseq's write lands mid-save.
    reopen_from_notice(&mut window);
    window.update(|_, cx| {
        assert_eq!(
            view.read(cx).editor.as_ref().map(|editor| &editor.task),
            Some(&alpha)
        );
    });
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("alpha retried", window, cx));
        });
    });
    std::fs::write(page_path(&graph), durable_page("alpha rewritten again")).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
    });
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            held_draft_texts(app),
            vec!["alpha retried".to_owned()],
            "the failed retry is the draft, not an addition to it"
        );
    });

    // Reopening shows that one version, never both.
    reopen_from_notice(&mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the draft reopens");
        assert_eq!(editor.input.read(cx).value().as_ref(), "alpha retried");
    });
}
#[gpui::test]
fn an_inline_edit_that_lands_leaves_the_recovered_draft_held(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        concat!(
            "- DOING Parent\n",
            "  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - TODO Child\n",
            "    id:: 22222222-2222-2222-2222-222222222222\n",
        ),
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();

    // Retitle the subtask while Logseq rewrites it: the title write is refused and its text is
    // held as a draft of the subtask.
    let child_row = window.debug_bounds("outline-row-0").unwrap().center();
    window.simulate_click(child_row, Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("Child draft", window, cx));
    });
    let outside = concat!(
        "- DOING Parent\n",
        "  id:: 11111111-1111-1111-1111-111111111111\n",
        "  - TODO Child, from Logseq\n",
        "    id:: 22222222-2222-2222-2222-222222222222\n",
    );
    std::fs::write(page_path(&graph), outside).unwrap();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), outside);
    let child = window.update(|_, cx| {
        let app = view.read(cx);
        let draft = app
            .recovered_drafts
            .first()
            .expect("the refused title is held");
        assert_eq!(draft.text, "Child draft");
        draft.task.clone()
    });

    // The reader retitles the same subtask from its on-disk text and that write lands.
    let child_row = window.debug_bounds("outline-row-0").unwrap().center();
    window.simulate_click(child_row, Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let input = app
                .editor
                .as_ref()
                .unwrap()
                .block
                .as_ref()
                .unwrap()
                .input
                .clone();
            input.update(cx, |input, cx| input.set_value("Child inline", window, cx));
        });
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    let written = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(written.contains("Child inline"), "{written}");
    window.update(|_, cx| {
        let app = view.read(cx);
        let draft = held_draft(app, &child)
            .expect("a title write that did not come from the draft leaves it held");
        assert_eq!(draft.text, "Child draft");
        assert_eq!(app.recovered_drafts.len(), 1);
    });

    // What the notice offers to copy is still the held draft, not the title that just landed.
    window.update(|window, cx| window.draw(cx).clear(cx));
    let copy = find_control(&mut window, "copy-draft").bounds().center();
    window.simulate_click(copy, Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("Child draft")
        );
    });
}

#[gpui::test]
fn two_subtask_drafts_stay_with_their_own_tasks(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        concat!(
            "- DOING Parent\n",
            "  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - TODO First\n",
            "    id:: 22222222-2222-2222-2222-222222222222\n",
            "  - TODO Second\n",
            "    id:: 33333333-3333-3333-3333-333333333333\n",
        ),
    );
    window.simulate_resize(gpui::size(px(1040.), px(800.)));
    window.simulate_keystrokes("j e");
    window.run_until_parked();

    // Both subtasks are retitled while Logseq rewrites each of them in turn: each title write is
    // refused as stale and its text becomes that subtask's draft.
    for (row, title, changed) in [
        (0, "First draft", "First, from Logseq"),
        (1, "Second draft", "Second, from Logseq"),
    ] {
        let bounds = window
            .debug_bounds(if row == 0 {
                "outline-row-0"
            } else {
                "outline-row-1"
            })
            .unwrap();
        window.simulate_click(bounds.center(), Modifiers::default());
        window.run_until_parked();
        window.update(|window, cx| {
            let input = view
                .read(cx)
                .editor
                .as_ref()
                .unwrap()
                .block
                .as_ref()
                .unwrap()
                .input
                .clone();
            input.update(cx, |input, cx| input.set_value(title, window, cx));
        });
        let outside = format!(
            concat!(
                "- DOING Parent\n",
                "  id:: 11111111-1111-1111-1111-111111111111\n",
                "  - TODO {first}\n",
                "    id:: 22222222-2222-2222-2222-222222222222\n",
                "  - TODO {second}\n",
                "    id:: 33333333-3333-3333-3333-333333333333\n",
            ),
            first = if row == 0 {
                changed
            } else {
                "First, from Logseq"
            },
            second = if row == 1 { changed } else { "Second" },
        );
        std::fs::write(page_path(&graph), &outside).unwrap();
        window.simulate_keystrokes("escape");
        window.run_until_parked();
        assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), outside);
    }

    let (first, second, texts) = window.update(|_, cx| {
        let app = view.read(cx);
        let by_title = |title: &str| {
            app.tasks
                .iter()
                .find(|task| task.title == title)
                .map(|task| task.id().clone())
                .unwrap()
        };
        (
            by_title("First, from Logseq"),
            by_title("Second, from Logseq"),
            held_draft_texts(app),
        )
    });
    assert_eq!(
        texts,
        vec!["First draft".to_owned(), "Second draft".to_owned()],
        "each subtask keeps its own text"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        let owners: Vec<_> = app
            .recovered_drafts
            .iter()
            .map(|draft| draft.task.clone())
            .collect();
        assert_eq!(owners, vec![first.clone(), second.clone()]);
    });

    // The notice shows the last draft (the second subtask); reopening it seeds only that text.
    reopen_from_notice(&mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the draft's task reopens");
        assert_eq!(editor.task, second);
        assert_eq!(editor.input.read(cx).value().as_ref(), "Second draft");
    });

    // The next-draft button moves the notice to the other subtask; reopening it switches the
    // Zoom and seeds only its own text.
    window.update(|window, cx| window.draw(cx).clear(cx));
    let next = find_control(&mut window, "move-draft-header")
        .bounds()
        .center();
    window.simulate_click(next, Modifiers::default());
    window.run_until_parked();
    reopen_from_notice(&mut window);
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the other draft's task reopens");
        assert_eq!(editor.task, first);
        assert_eq!(editor.input.read(cx).value().as_ref(), "First draft");
    });

    // Saving the first draft's retry writes only the first task and leaves the second held.
    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(true, cx)));
    });
    window.run_until_parked();
    let written = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(written.contains("First draft"), "{written}");
    assert!(written.contains("Second, from Logseq"), "{written}");
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(held_draft_texts(app), vec!["Second draft".to_owned()]);
        assert_eq!(app.recovered_drafts[0].task, second);
    });
}

#[gpui::test]
fn escaping_a_reopened_draft_writes_nothing(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    reopen_from_notice(&mut window);

    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.editor
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("alpha retried", window, cx));
        });
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha rewritten"),
        "Escape leaves the held draft in place and writes nothing"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none(), "Escape closes the Zoom");
        assert_eq!(
            held_draft_texts(app),
            vec!["alpha from the editor".to_owned()]
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn dismissing_a_reopened_draft_drops_a_queued_write_for_its_task(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_graph(cx, &durable_page("alpha"));
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            let editor = app.editor.as_ref().unwrap();
            editor.input.update(cx, |input, cx| {
                input.set_value("alpha from the editor", window, cx)
            });
        });
    });
    refresh(&graph, &durable_page("alpha rewritten"), &view, &mut window);
    reopen_from_notice(&mut window);
    let task = window.update(|_, cx| view.read(cx).recovered_drafts.first().unwrap().task.clone());
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            // A title write for the seeded task is still waiting behind other work in the queue
            // when the reader dismisses its draft.
            app.pending.push_back(Command::Edit {
                id: task.clone(),
                change: Change::Title("alpha dismissed".to_owned()),
            });
            app.dismiss_draft(window, cx);
            assert!(
                app.pending.is_empty(),
                "dismissing cancels the queued title write"
            );
        });
    });
    window.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha rewritten"),
        "the dismissed text never reaches the page"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.recovered_drafts.is_empty());
        assert!(app.editor.is_none());
    });
}

#[gpui::test]
fn a_note_edited_into_a_task_refreshes_the_list_and_the_zoom_outline(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{Modifiers, point, size};

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  id:: 61111111-1111-1111-1111-111111111111\n  - Note\n",
    );
    window.simulate_resize(size(px(1040.), px(800.)));
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    let row = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_click(row.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        let input = view
            .read(cx)
            .editor
            .as_ref()
            .unwrap()
            .block
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |input, cx| input.set_value("TODO Buy milk", window, cx));
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING Parent\n  id:: 61111111-1111-1111-1111-111111111111\n  - TODO Buy milk\n"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        let parent = app
            .tasks
            .iter()
            .find(|task| task.title == "Parent")
            .unwrap();
        let promoted = app
            .tasks
            .iter()
            .find(|task| task.title == "Buy milk")
            .expect("the edit reloads the list in place: the new task is already there");
        assert_eq!(promoted.status, logseq_graph::domain::TaskMarker::Todo);
        let entry = &parent.outline()[0];
        assert_eq!(entry.source(), "TODO Buy milk");
        assert_eq!(
            entry.task(),
            Some(promoted.id()),
            "the Zoom outline row now names the task"
        );
        assert_eq!(app.view_count(View::Today), 1);
        assert_eq!(
            app.view_count(View::Anytime),
            1,
            "the date-less TODO is listed in Anytime"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().task,
            parent.id().clone(),
            "the Zoom stays on the task whose outline was edited"
        );
    });

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Anytime, window, cx));
    });
    window.run_until_parked();
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    let promoted_row = window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .position(|task| task.title == "Buy milk")
            .unwrap()
    });
    assert!(
        window.debug_bounds(row_selector(promoted_row)).is_some(),
        "the promoted task is drawn as a row in Anytime"
    );
}

#[gpui::test]
fn new_blocks_typed_as_tasks_are_promoted_and_listed(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, size};

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  id:: 61111111-1111-1111-1111-111111111111\n  - Note\n",
    );
    window.simulate_resize(size(px(1040.), px(800.)));
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    window.run_until_parked();
    let add = window.debug_bounds("outline-add-block").unwrap();
    window.simulate_click(add.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_input("TODO Buy milk");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.simulate_input("DOING Second");
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        "- DOING Parent\n  id:: 61111111-1111-1111-1111-111111111111\n  - Note\n  - TODO Buy milk\n  - DOING Second\n"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        let parent = app
            .tasks
            .iter()
            .find(|task| task.title == "Parent")
            .unwrap();
        let outline: Vec<_> = parent
            .outline()
            .iter()
            .map(|entry| (entry.source(), entry.task().is_some()))
            .collect();
        assert_eq!(
            outline,
            [
                ("Note", false),
                ("TODO Buy milk", true),
                ("DOING Second", true)
            ]
        );
        let bought = app
            .tasks
            .iter()
            .find(|task| task.title == "Buy milk")
            .expect("the appended block is listed as a task");
        assert_eq!(bought.status, logseq_graph::domain::TaskMarker::Todo);
        let second = app
            .tasks
            .iter()
            .find(|task| task.title == "Second")
            .expect("the block added by Enter is listed as a task");
        assert_eq!(second.status, logseq_graph::domain::TaskMarker::Doing);
        assert_eq!(
            app.view_count(View::Today),
            2,
            "the DOING parent and the DOING new block"
        );
        assert_eq!(app.view_count(View::Anytime), 1, "the TODO new block");
    });

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.switch_view(View::Today, window, cx));
    });
    window.run_until_parked();
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
    let second_row = window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .position(|task| task.title == "Second")
            .unwrap()
    });
    assert!(
        window.debug_bounds(row_selector(second_row)).is_some(),
        "the promoted DOING block is drawn as a row in Today"
    );
}

/// A static `task-row-N` selector for the task at `index`, as `debug_bounds` requires.
fn row_selector(index: usize) -> &'static str {
    [
        "task-row-0",
        "task-row-1",
        "task-row-2",
        "task-row-3",
        "task-row-4",
        "task-row-5",
    ]
    .get(index)
    .copied()
    .expect("these tests keep fewer than six task rows")
}

#[gpui::test]
fn wide_pane_resizes_by_drag_and_keyboard_and_persists_the_width(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, point, px, size};

    let (tmp, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    let config_file = tmp.path().join("config.json");
    window.update(|_, cx| {
        view.update(cx, |app, _| app.config_file = Some(config_file.clone()));
    });
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j");
    window.simulate_keystrokes("e");
    window.run_until_parked();

    let pane = window.debug_bounds("zoom-pane").expect("wide window pane");
    assert_eq!(pane.size.width, px(638.), "default formula at 1400px");
    let separator = window
        .debug_bounds("zoom-pane-separator")
        .expect("the divider is painted");
    let at = separator.center();
    window.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(
        point(at.x - px(40.), at.y),
        Some(gpui::MouseButton::Left),
        Modifiers::default(),
    );
    window.simulate_mouse_up(
        point(at.x - px(40.), at.y),
        gpui::MouseButton::Left,
        Modifiers::default(),
    );
    window.run_until_parked();
    let pane = window.debug_bounds("zoom-pane").unwrap();
    assert_eq!(pane.size.width, px(678.), "dragging left grows the pane");
    assert_eq!(
        Config::load_from(&config_file).zoom_pane_width,
        Some(678),
        "the dragged width is written to settings"
    );

    // The divider is keyboard-focusable and nudges by a fixed step.
    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    window.simulate_click(separator.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_keystrokes("left");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(694.),
        "Left widens the pane"
    );
    assert_eq!(Config::load_from(&config_file).zoom_pane_width, Some(694));

    // The saved width is read back by a fresh launch.
    let (tasks, root) = window.update(|_, cx| {
        let app = view.read(cx);
        (app.tasks.clone(), app.root.clone())
    });
    let saved = Config::load_from(&config_file);
    let (_view, mut reopened) = window_view(cx, |window, cx| {
        let mut app = TodoApp::with_config(
            Locale::resolve(None),
            fixture_clock,
            saved,
            Some(config_file),
            window,
            cx,
        );
        app.tasks = tasks;
        app.root = root;
        app
    });
    reopened.simulate_resize(size(px(1400.), px(800.)));
    reopened.run_until_parked();
    reopened.update(|window, cx| {
        _view.update(cx, |app, cx| app.show_editor(0, window, cx));
    });
    reopened.run_until_parked();
    assert_eq!(
        reopened.debug_bounds("zoom-pane").unwrap().size.width,
        px(694.),
        "the width survives a restart"
    );
}

#[gpui::test]
fn wide_pane_toggle_full_page_escape_hatch_and_focus_move(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, size};

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j");
    for keys in ["ctrl-i", "cmd-i"] {
        window.simulate_keystrokes(keys);
        window.run_until_parked();
        assert!(
            window.debug_bounds("zoom-pane").is_some(),
            "{keys} opens the side pane"
        );
        window.simulate_keystrokes(keys);
        window.run_until_parked();
        assert!(
            window.debug_bounds("zoom-pane").is_none(),
            "{keys} closes the side pane"
        );
    }

    window.simulate_keystrokes("e");
    window.run_until_parked();
    let full = window.debug_bounds("open-full-page").expect("escape hatch");
    window.simulate_click(full.center(), Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("zoom-pane").is_none(),
        "the full page replaces the split"
    );
    assert!(
        window.debug_bounds("open-in-pane").is_some(),
        "the full page offers the way back to the pane"
    );
    let back = window.debug_bounds("open-in-pane").unwrap();
    window.simulate_click(back.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-pane").is_some());
    assert!(window.debug_bounds("open-full-page").is_some());

    // F6 moves focus between the list and the pane; j/k only follows while the list has focus.
    window.simulate_keystrokes("f6");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.pane_focus.is_focused(window), "F6 focuses the pane");
        assert!(!app.focus.is_focused(window));
    });
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.tasks[app.task_index(app.selected.as_ref().unwrap()).unwrap()].title,
            "First task",
            "j in the pane does not move the list selection"
        );
        assert_eq!(
            app.tasks[app.task_index(&app.editor.as_ref().unwrap().task).unwrap()].title,
            "First task"
        );
    });
    window.simulate_keystrokes("f6");
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(view.read(cx).focus.is_focused(window), "F6 returns to list");
    });
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.tasks[app.task_index(app.selected.as_ref().unwrap()).unwrap()].title,
            "Second task"
        );
        assert_eq!(
            app.tasks[app.task_index(&app.editor.as_ref().unwrap().task).unwrap()].title,
            "Second task",
            "j in the list follows into the pane"
        );
    });

    // First Escape leaves the title field; the next closes the pane back to the list.
    let title = window
        .debug_bounds("zoom-title-preview")
        .expect("the rendered title");
    window.simulate_click(title.center(), Modifiers::default());
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-title-editor").is_some());
    window.simulate_input("!");
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.zoom_typing(window, cx));
        assert_eq!(
            app.tasks
                .iter()
                .find(|task| task.title.starts_with("Second task"))
                .unwrap()
                .title,
            "Second task",
        );
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_some(), "first Escape keeps the Zoom open");
        assert!(!app.zoom_typing(window, cx), "the title field is left");
        assert!(app.focus.is_focused(window));
    });
    assert!(window.debug_bounds("zoom-pane").is_some());
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none(), "second Escape closes the pane");
        assert!(app.focus.is_focused(window), "focus returns to the list");
    });
    assert!(window.debug_bounds("zoom-pane").is_none());
}

#[gpui::test]
fn wide_pane_does_not_follow_jk_while_detail_controls_are_open(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, size};

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING [#A] First task\n  SCHEDULED: <2026-12-01 Tue>\n- DOING Second task\n  SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let id = window.update(|_, cx| view.read(cx).editor.as_ref().unwrap().task.clone());
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.open_repeat_editor(&id, cx));
    });
    window.run_until_parked();
    assert!(window.debug_bounds("repeat-editor").is_some());
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.tasks[app.task_index(&id).unwrap()].title, "First task");
        assert_eq!(app.editor.as_ref().unwrap().task, id);
    });
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        assert!(app.editor.as_ref().unwrap().repeat.is_none());
        assert!(!app.zoom_typing(window, cx));
    });
    assert!(window.debug_bounds("repeat-editor").is_none());

    // A priority menu has focus while open; j must not change the task behind it.
    let priority = window.debug_bounds("priority-flag-content").unwrap();
    window.simulate_click(priority.center(), Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("task-picker-surface").is_some(),
        "the priority menu is open"
    );
    let before = window.update(|_, cx| {
        let app = view.read(cx);
        (
            app.selected.clone(),
            app.editor.as_ref().unwrap().task.clone(),
        )
    });
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(app.selected, before.0);
        assert_eq!(app.editor.as_ref().unwrap().task, before.1);
    });
}

#[gpui::test]
fn wide_pane_caps_and_centers_the_list_on_ultrawide(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(size(px(2400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let list = window.debug_bounds("task-list-viewport").unwrap();
    let row = window.debug_bounds("task-row-0").unwrap();
    assert!(list.size.width > crate::ui::theme::Tokens::LIST_COLUMN_WIDTH);
    assert!(
        row.size.width <= px(700.),
        "row content stays inside the capped column: {row:?}"
    );
    let row_center = (row.left() + row.right()) / 2.;
    let list_center = (list.left() + list.right()) / 2.;
    assert!(
        (row_center - list_center).as_f32().abs() <= 1.5,
        "the capped column is centered: {row:?} in {list:?}"
    );
}

#[gpui::test]
fn wide_pane_deep_nesting_fits_at_the_narrowest_width(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let source: String = (0..8)
        .map(|level| format!("{}- DOING Level {level}\n", "  ".repeat(level)))
        .collect();
    let (_graph, view, mut window) = open_rooted_graph(cx, &source);
    let ids: Vec<_> = window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .map(|task| task.id().clone())
            .collect()
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            for id in ids {
                app.list_expansion.insert(id, true);
            }
            cx.notify();
        });
    });
    window.simulate_resize(size(px(1180.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let first = window.debug_bounds("task-row-0").unwrap();
    let last = window.debug_bounds("task-row-7").unwrap();
    let list = window.debug_bounds("task-list-viewport").unwrap();
    assert!(
        (last.left() - first.left()).as_f32() <= 3.0 * 26.0 + 0.5,
        "narrow pane mode caps indentation: {first:?} -> {last:?}"
    );
    assert!(
        last.right() <= list.right() + px(0.5),
        "the deepest row stays inside the list: {last:?} in {list:?}"
    );
}

#[gpui::test]
fn wide_pane_keeps_the_previous_task_when_the_selected_one_has_a_held_draft(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::size;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let first = window.update(|_, cx| view.read(cx).editor.as_ref().unwrap().task.clone());
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            let second = app.tasks[1].id().clone();
            app.recovered_drafts
                .push(draft_for_first_task(app, "held draft"));
            app.recovered_drafts[0].task = second;
            cx.notify();
        });
    });
    window.simulate_keystrokes("j");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert_eq!(
            app.tasks[app.task_index(app.selected.as_ref().unwrap()).unwrap()].title,
            "Second task",
            "the list selection still moves"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().task,
            first,
            "the pane stays on the task it may edit"
        );
    });
}

#[gpui::test]
fn calendar_keeps_full_page_zoom_on_wide_windows(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.switch_view(View::Calendar, window, cx);
            app.show_editor(0, window, cx);
        });
    });
    window.run_until_parked();
    assert!(window.debug_bounds("zoom-pane").is_none());
    assert!(window.debug_bounds("task-zoom").is_some());
}

#[gpui::test]
fn resetting_the_pane_width_from_settings_restores_the_default(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    cx.update(gpui_component::init);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("config.json");
    let config = Config {
        zoom_pane_width: Some(520),
        ..Config::default()
    };
    config.save_to(&file).unwrap();
    let (app, mut window) = window_view(cx, |window, cx| {
        TodoApp::with_config(
            Locale::resolve(None),
            fixture_clock,
            Config::load_from(&file),
            Some(file.clone()),
            window,
            cx,
        )
    });
    window.update(|window, cx| {
        app.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    let reset = window
        .debug_bounds("settings-pane-width-reset")
        .expect("the reset action is on the settings page");
    window.simulate_click(reset.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert_eq!(app.read(cx).config.zoom_pane_width, None);
    });
    assert_eq!(Config::load_from(&file).zoom_pane_width, None);
}

/// Tabs until `id` is the focused control, so a test can start from a list-side child control
/// rather than from the list root.
fn tab_until_focused(window: &mut gpui::VisualTestContext, id: &'static str) {
    for _ in 0..64 {
        let focused = window.update(|window, _| {
            gpui_base::test_support::find(window, &[], &id.into())
                .expect("control is painted")
                .focused()
                == Some(true)
        });
        if focused {
            return;
        }
        window.simulate_keystrokes("tab");
    }
    panic!("{id:?} was not reachable by Tab");
}

#[gpui::test]
fn narrow_preview_indentation_uses_the_same_list_width_as_rows(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let notes: String = (1..=8)
        .map(|level| format!("{}- Note {level}\n", "  ".repeat(level)))
        .collect();
    let source = format!("- DOING Parent\n{notes}");
    let (_graph, view, mut window) = open_rooted_graph(cx, &source);
    window.simulate_resize(size(px(1180.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();

    let first = window
        .debug_bounds("task-child-0")
        .expect("first preview note");
    let deepest = window
        .debug_bounds("task-child-7")
        .expect("eighth preview note");
    let list = window.debug_bounds("task-list-viewport").unwrap();
    assert!(
        (deepest.left() - first.left()).as_f32() <= 3.0 * 26.0,
        "narrow split caps preview indentation: {first:?} -> {deepest:?}"
    );
    assert!(
        deepest.right() <= list.right() + px(0.5),
        "preview stays inside the narrow list: {deepest:?} in {list:?}"
    );

    // A roomier split window has a list wider than the narrow threshold and restores full indent.
    window.simulate_resize(size(px(1700.), px(800.)));
    window.run_until_parked();
    let first = window.debug_bounds("task-child-0").unwrap();
    let deepest = window.debug_bounds("task-child-7").unwrap();
    let list = window.debug_bounds("task-list-viewport").unwrap();
    assert!(
        (deepest.left() - first.left()).as_f32() > 3.0 * 26.0,
        "a roomy list keeps deeper preview indentation: {first:?} -> {deepest:?}"
    );
    assert!(
        deepest.right() <= list.right() + px(0.5),
        "preview still fits: {deepest:?} in {list:?}"
    );
}

#[gpui::test]
fn roomier_split_window_keeps_deep_task_row_indentation(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let source: String = (0..8)
        .map(|level| format!("{}- DOING Level {level}\n", "  ".repeat(level)))
        .collect();
    let (_graph, view, mut window) = open_rooted_graph(cx, &source);
    let ids: Vec<_> = window.update(|_, cx| {
        view.read(cx)
            .tasks
            .iter()
            .map(|task| task.id().clone())
            .collect()
    });
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            for id in ids {
                app.list_expansion.insert(id, true);
            }
            cx.notify();
        });
    });
    window.simulate_resize(size(px(1700.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    let first = window.debug_bounds("task-row-0").unwrap();
    let last = window.debug_bounds("task-row-7").unwrap();
    let list = window.debug_bounds("task-list-viewport").unwrap();
    assert!(
        (last.left() - first.left()).as_f32() > 3.0 * 26.0,
        "a 700px list is not capped to three indent levels: {first:?} -> {last:?}"
    );
    assert!(last.right() <= list.right() + px(0.5));
}

#[gpui::test]
fn f6_moves_from_list_and_pane_child_controls_and_shows_pane_focus(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(gpui::size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();

    // A focused list-side child button goes to the pane in one press.
    tab_until_focused(&mut window, "settings");
    window.update(|window, cx| {
        assert!(!view.read(cx).focus.is_focused(window));
    });
    window.simulate_keystrokes("f6");
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(view.read(cx).pane_focus.is_focused(window));
    });
    assert!(
        window.debug_bounds("zoom-pane-focus-ring").is_some(),
        "keyboard focus on the pane is visible"
    );

    // A focused pane child (the title field) returns to the list root in one press.
    let title = window.debug_bounds("zoom-title-preview").unwrap();
    window.simulate_click(title.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(view.read(cx).zoom_typing(window, cx));
    });
    window.simulate_keystrokes("f6");
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(view.read(cx).focus.is_focused(window));
    });
    assert!(window.debug_bounds("zoom-pane-focus-ring").is_none());

    // The same one-press move works from the held draft notice's button.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.recovered_drafts
                .push(draft_for_first_task(app, "held draft"));
            cx.notify();
        });
    });
    window.run_until_parked();
    tab_until_focused(&mut window, "copy-draft");
    window.simulate_keystrokes("f6");
    window.run_until_parked();
    window.update(|window, cx| {
        assert!(view.read(cx).pane_focus.is_focused(window));
    });
}

#[gpui::test]
fn zoom_pane_splitter_exposes_description_and_width_to_accessibility(
    cx: &mut gpui::TestAppContext,
) {
    let (_graph, view, mut window) = open_rooted_graph(cx, "- DOING First task\n");
    window.simulate_resize(gpui::size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();

    let hint = Locale::resolve(None).text("resize-pane-hint");
    let splitter = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"zoom-pane-separator".into())
            .expect("the splitter is painted")
    });
    assert_eq!(splitter.role(), Some(gpui::Role::Splitter));
    assert_eq!(splitter.description(), Some(hint.as_str()));
    assert_eq!(splitter.numeric_value(), Some(638.));
}

#[gpui::test]
fn saved_pane_width_clamps_to_the_current_window_and_restores_on_widen(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::size;

    let (_graph, view, mut window) = open_rooted_graph(cx, "- DOING First task\n");
    let _config_tmp = tempfile::tempdir().unwrap();
    let config_file = _config_tmp.path().join("config.json");
    std::fs::write(
        &config_file,
        serde_json::to_string_pretty(&Config {
            zoom_pane_width: Some(1200),
            ..Config::default()
        })
        .unwrap(),
    )
    .unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.config = Config::load_from(&config_file);
            app.config_file = Some(config_file.clone());
        });
    });
    window.simulate_resize(size(px(1180.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.),
        "a saved width larger than the window is clamped to leave 460px for the list"
    );

    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(696.),
        "clamped to the 60%/760px ceiling at 1400px"
    );

    window.simulate_resize(size(px(1800.), px(800.)));
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(760.),
        "clamped to the absolute 760px ceiling"
    );

    // Below-min saved width and restore-on-widen with a width that fits.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.config.zoom_pane_width = Some(100);
            cx.notify();
        });
    });
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(320.),
        "saved width below the minimum is clamped up"
    );
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.config.zoom_pane_width = Some(678);
            cx.notify();
        });
    });
    window.simulate_resize(size(px(1180.), px(800.)));
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.)
    );
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(678.),
        "the saved width comes back when the window widens"
    );
}

#[gpui::test]
fn divider_drag_clamps_double_click_resets_and_shrinking_mid_drag_does_not_save(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{Modifiers, MouseButton, point, size};

    let (tmp, view, mut window) = open_rooted_graph(cx, "- DOING First task\n");
    let config_file = tmp.path().join("config.json");
    window.update(|_, cx| {
        view.update(cx, |app, _| app.config_file = Some(config_file.clone()));
    });
    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();

    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    let at = separator.center();
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(
        point(px(1360.), at.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    window.simulate_mouse_up(
        point(px(1360.), at.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(320.)
    );
    assert_eq!(Config::load_from(&config_file).zoom_pane_width, Some(320));

    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    let at = separator.center();
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(
        point(px(20.), at.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    window.simulate_mouse_up(
        point(px(20.), at.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(696.)
    );
    assert_eq!(Config::load_from(&config_file).zoom_pane_width, Some(696));

    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    let at = separator.center();
    window.simulate_event(gpui::MouseDownEvent {
        position: at,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    window.simulate_event(gpui::MouseUpEvent {
        position: at,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    window.run_until_parked();
    assert_eq!(
        Config::load_from(&config_file).zoom_pane_width,
        None,
        "double-click on the divider resets to the default"
    );
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(638.)
    );

    // Start another drag, shrink below the threshold before release, and check nothing is saved.
    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    let at = separator.center();
    window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(
        point(at.x - px(40.), at.y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    window.simulate_resize(size(px(1040.), px(800.)));
    window.run_until_parked();
    window.simulate_mouse_up(
        point(at.x - px(40.), at.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    window.run_until_parked();
    assert_eq!(Config::load_from(&config_file).zoom_pane_width, None);
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(!app.pane_resizing);
        assert!(!app.pane_resize_dirty);
    });
}

#[gpui::test]
fn nudge_at_clamp_max_does_not_persist_a_default_width(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (tmp, view, mut window) = open_rooted_graph(cx, "- DOING First task\n");
    let config_file = tmp.path().join("config.json");
    window.update(|_, cx| {
        view.update(cx, |app, _| app.config_file = Some(config_file.clone()));
    });
    window.simulate_resize(gpui::size(px(1180.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.)
    );

    let separator = window.debug_bounds("zoom-pane-separator").unwrap();
    window.simulate_click(separator.center(), Modifiers::default());
    window.run_until_parked();
    window.simulate_keystrokes("left");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.)
    );
    assert_eq!(
        Config::load_from(&config_file).zoom_pane_width,
        None,
        "a nudge blocked by the clamp does not save a redundant width"
    );
}

#[gpui::test]
fn side_pane_toggle_is_a_noop_below_threshold_and_on_calendar(cx: &mut gpui::TestAppContext) {
    use gpui::size;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(size(px(1040.), px(800.)));
    window.run_until_parked();
    window.simulate_keystrokes("j");
    for keys in ["ctrl-i", "cmd-i"] {
        window.simulate_keystrokes(keys);
        window.run_until_parked();
        window.update(|_, cx| assert!(view.read(cx).editor.is_none(), "{keys} below threshold"));
    }

    window.simulate_resize(size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            app.switch_view(View::Calendar, window, cx);
        });
    });
    window.run_until_parked();
    for keys in ["ctrl-i", "cmd-i"] {
        window.simulate_keystrokes(keys);
        window.run_until_parked();
        window.update(|_, cx| assert!(view.read(cx).editor.is_none(), "{keys} on Calendar"));
        assert!(window.debug_bounds("zoom-pane").is_none());
    }
}

#[gpui::test]
fn full_page_escape_hatch_state_resets_when_the_zoom_closes(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, view, mut window) =
        open_rooted_graph(cx, "- DOING First task\n- DOING Second task\n");
    window.simulate_resize(gpui::size(px(1400.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();

    let full = window.debug_bounds("open-full-page").unwrap();
    window.simulate_click(full.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(view.read(cx).zoom_full_page);
    });
    assert!(window.debug_bounds("zoom-pane").is_none());

    window.simulate_keystrokes("escape");
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(app.editor.is_none());
        assert!(
            !app.zoom_full_page,
            "closing the full-page Zoom clears the override"
        );
    });

    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert!(
        window.debug_bounds("zoom-pane").is_some(),
        "reopening on a wide window returns to the side pane"
    );
    window.update(|_, cx| assert!(!view.read(cx).zoom_full_page));
}

#[gpui::test]
fn settings_reset_changes_the_rendered_pane_width_and_shows_effective_width(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    let (tmp, view, mut window) = open_rooted_graph(cx, "- DOING First task\n");
    let config_file = tmp.path().join("config.json");
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            app.config.zoom_pane_width = Some(520);
            app.config_file = Some(config_file.clone());
        });
    });
    window.simulate_resize(gpui::size(px(1180.), px(800.)));
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.)
    );

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    let shown = window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &"settings-pane-width-value".into())
            .expect("the settings row shows the effective width")
            .value()
            == Some("480 px")
    });
    assert!(shown, "Settings shows the clamped effective width");

    let reset = window.debug_bounds("settings-pane-width-reset").unwrap();
    window.simulate_click(reset.center(), Modifiers::default());
    window.run_until_parked();
    assert_eq!(Config::load_from(&config_file).zoom_pane_width, None);

    window.update(|window, cx| {
        view.update(cx, |app, cx| app.close_surface(window, cx));
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(480.),
        "the default formula at 1180px is also 480px"
    );

    // At 1400px the same reset is visible: saved 520 vs default 638.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.config.zoom_pane_width = Some(520);
            cx.notify();
        });
    });
    window.simulate_resize(gpui::size(px(1400.), px(800.)));
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(520.)
    );
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.open_settings(window, cx));
    });
    window.run_until_parked();
    let reset = window.debug_bounds("settings-pane-width-reset").unwrap();
    window.simulate_click(reset.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|window, cx| {
        view.update(cx, |app, cx| app.close_surface(window, cx));
    });
    window.run_until_parked();
    window.simulate_keystrokes("e");
    window.run_until_parked();
    assert_eq!(
        window.debug_bounds("zoom-pane").unwrap().size.width,
        px(638.),
        "Settings Reset restores the default rendered width"
    );
}

#[gpui::test]
fn outline_subtask_dates_and_priority_edit_without_zooming_in(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - TODO Child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let parent = window.update(|_, cx| {
        view.read(cx)
            .editor
            .as_ref()
            .expect("the parent is open")
            .task
            .clone()
    });
    let click = |window: &mut gpui::VisualTestContext, selector: &'static str| {
        let target = window
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"));
        window.simulate_click(target.center(), Modifiers::default());
        window.run_until_parked();
    };
    let hover = |window: &mut gpui::VisualTestContext, selector: &'static str| {
        let target = window
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"));
        window.simulate_mouse_move(target.center(), None, Modifiers::default());
        window.run_until_parked();
    };

    hover(&mut window, "outline-row-0");
    click(&mut window, "outline-row-action-scheduled");
    assert!(
        window.debug_bounds("row-planning-menu").is_some(),
        "the nested task's scheduled picker opens in place"
    );
    click(&mut window, "row-date-tomorrow");
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(page.contains("    SCHEDULED: <2026-12-02 Wed>"), "{page}");

    hover(&mut window, "outline-row-0");
    click(&mut window, "outline-row-action-deadline");
    assert!(
        window.debug_bounds("row-planning-menu").is_some(),
        "the nested task's deadline picker opens in place"
    );
    click(&mut window, "row-date-tomorrow");
    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        page.contains("    SCHEDULED: <2026-12-02 Wed> DEADLINE: <2026-12-02 Wed>"),
        "{page}"
    );

    hover(&mut window, "outline-row-0");
    click(&mut window, "outline-task-priority-slot");
    assert!(
        window.debug_bounds("task-picker-surface").is_some(),
        "the nested task's priority picker opens in place"
    );
    click(&mut window, "priority-choice-A");

    let page = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert_eq!(
        page,
        "- DOING Parent\n  - TODO [#A] Child\n    SCHEDULED: <2026-12-02 Wed> DEADLINE: <2026-12-02 Wed>\n"
    );
    assert!(
        window.debug_bounds("outline-task-priority").is_some(),
        "the nested task's set priority chip shows in the outline"
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        let editor = app.editor.as_ref().expect("the parent stays open");
        assert_eq!(editor.task, parent, "the edits stay in the parent outline");
        assert!(
            editor.block.is_none(),
            "clicking the controls does not start editing the title"
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}

#[gpui::test]
fn outline_subtask_actions_do_not_squeeze_the_title_in_the_narrow_pane(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::size;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - TODO Child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_resize(size(px(1180.), px(800.)));
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.config.zoom_pane_width = Some(320);
            app.focus.focus(window, cx);
            cx.notify();
        });
    });
    window.run_until_parked();
    window.simulate_keystrokes("j e");
    window.run_until_parked();

    let row = window.debug_bounds("outline-row-0").unwrap();
    let title = window.debug_bounds("outline-task-title-slot-0").unwrap();
    let slot = window.debug_bounds("outline-task-priority-slot").unwrap();
    let scheduled = window.debug_bounds("outline-row-action-scheduled").unwrap();
    assert!(
        row.right() - title.right() <= px(13.),
        "the title keeps the row's full width at rest: {title:?} in {row:?}"
    );
    assert!(
        title.right() >= slot.left(),
        "the action cluster overlays the row end instead of reserving a column: {title:?} -> {slot:?}"
    );
    assert!(
        slot.right() <= row.right() + px(0.5),
        "the priority control stays inside the row: {slot:?} in {row:?}"
    );
    assert!(
        scheduled.left() >= row.left(),
        "the date control stays inside the row: {scheduled:?} in {row:?}"
    );
}

#[gpui::test]
fn outline_subtask_title_end_is_clickable_at_rest(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - TODO Child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    assert!(
        window.debug_bounds("outline-row-actions-shield").is_some(),
        "the cluster is shielded at rest"
    );

    // A click on the title's right end without a preceding hover reaches the row, not the hidden
    // date/priority controls.
    let shield = window.debug_bounds("outline-row-actions-shield").unwrap();
    window.simulate_click(shield.center(), Modifiers::default());
    window.run_until_parked();
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.editor
                .as_ref()
                .is_some_and(|editor| editor.block.is_some()),
            "the title editor opens from the right end at rest"
        );
    });
    assert!(window.debug_bounds("row-planning-menu").is_none());
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    // Hovering the row reveals the cluster and removes the shield, so its controls take clicks.
    let row = window.debug_bounds("outline-row-0").unwrap();
    window.simulate_mouse_move(row.center(), None, Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("outline-row-actions-shield").is_none(),
        "hovering reveals the controls and drops the shield"
    );
    let scheduled = window.debug_bounds("outline-row-action-scheduled").unwrap();
    window.simulate_click(scheduled.center(), Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("row-planning-menu").is_some(),
        "the revealed scheduled control opens its picker"
    );
}

#[gpui::test]
fn outline_subtask_controls_are_hidden_while_busy(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - TODO Child\n    SCHEDULED: <2026-12-01 Tue>\n",
    );
    window.simulate_keystrokes("j e");
    window.run_until_parked();
    let scheduled = window
        .debug_bounds("outline-row-action-scheduled")
        .expect("the scheduled control is painted while idle");
    let source = std::fs::read_to_string(page_path(&graph)).unwrap();

    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.in_flight = true;
            cx.notify();
        });
    });
    window.run_until_parked();
    for selector in [
        "outline-row-action-scheduled",
        "outline-row-action-deadline",
        "outline-task-priority-slot",
        "outline-row-actions-shield",
    ] {
        assert!(
            window.debug_bounds(selector).is_none(),
            "{selector} is not painted while busy"
        );
    }
    window.simulate_click(scheduled.center(), Modifiers::default());
    window.run_until_parked();
    assert!(
        window.debug_bounds("row-planning-menu").is_none(),
        "a busy outline row cannot open a control popover"
    );
    assert_eq!(std::fs::read_to_string(page_path(&graph)).unwrap(), source);
    window.simulate_keystrokes("escape");
    window.run_until_parked();

    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.in_flight = false;
            cx.notify();
        });
    });
    window.run_until_parked();
    assert!(
        window
            .debug_bounds("outline-row-action-scheduled")
            .is_some(),
        "the controls return when the write settles"
    );
}
