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
    let before = window.update(|_, cx| input.read(cx).input_bounds().size.height);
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
            app.external_draft.clone().expect("the draft is kept"),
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
            assert!(app.save_editor(cx));
        });
    });
    window.run_until_parked();
    window.update(|window, cx| {
        let app = view.read(cx);
        let draft = app.external_draft.as_ref().expect("the draft is kept");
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
            assert!(app.save_editor(cx));
            // A second save event can arrive while the first is still running.
            app.save_editor(cx);
        });
    });
    window.run_until_parked();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            // The blur callback uses the same save path.
            app.save_editor(cx);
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
            .external_draft
            .as_ref()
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
fn zoom_task_ancestors_are_crumbs_that_zoom_in(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;

    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- DOING Parent\n  - A note\n    - TODO Child\n      - Detail\n",
    );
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
            app.external_draft.as_ref().map(|draft| draft.text.as_str()),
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
                .external_draft
                .as_ref()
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
    window.update(|_, cx| assert!(view.read(cx).external_draft.is_none()));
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
        .update(|_, cx| view.read(cx).external_draft.clone())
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
            .draft_task_index()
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
            app.external_draft.as_ref().map(|held| held.text.as_str()),
            Some("alpha from the editor"),
            "reopening leaves the draft in place"
        );
    });

    // Retrying the save against the current task lands the draft and drops it.
    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(cx)));
    });
    window.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(page_path(&graph)).unwrap(),
        durable_page("alpha from the editor")
    );
    window.update(|_, cx| {
        let app = view.read(cx);
        assert!(
            app.external_draft.is_none(),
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
        assert!(app.external_draft.is_none());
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
                .external_draft
                .as_ref()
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
            app.external_draft.as_ref().map(|draft| draft.text.as_str()),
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
            app.external_draft.as_ref().map(|draft| &draft.task)
        );
        assert_eq!(editor.input.read(cx).value().as_ref(), "Mine");
        assert!(app.external_draft.is_some());
    });

    window.update(|_, cx| {
        view.update(cx, |app, cx| assert!(app.save_editor(cx)));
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
        assert!(app.external_draft.is_none());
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
            app.external_draft.as_ref().map(|draft| &draft.task)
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
            assert!(app.save_editor(cx));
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
        assert!(app.external_draft.is_none());
        assert!(
            app.editor.is_none(),
            "the dismissed Zoom is closed instead of holding the pre-retry title"
        );
        assert!(app.error.is_none(), "{:?}", app.error);
    });
}
