//! The card review page: what a reader compares before choosing a grade.

use gpui::{ElementId, IntoElement as _, Modifiers, point, size};

use super::*;

fn draw(view: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
}

/// Paints a window rooted in [`gpui_component::Root`] the way a frame does. Drawing the app entity
/// directly bypasses the root's deferred layer, which only a rooted window can draw.
fn paint(window: &mut gpui::VisualTestContext) {
    window.update(|window, cx| window.draw(cx).clear(cx));
}

/// The center of the first element carrying `name` as its id or debug selector.
fn center_of(
    window: &mut gpui::VisualTestContext,
    name: &str,
) -> Option<gpui::Point<gpui::Pixels>> {
    window
        .debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
        .or_else(|| {
            window.update(|window, _| {
                gpui_base::test_support::find_all(window, &[], &ElementId::Name(name.into()))
                    .into_iter()
                    .next()
                    .map(|found| found.bounds())
            })
        })
        .map(|bounds| bounds.center())
}

/// Whether `name` was on screen in the last frame painted: a plain element carries it as its debug
/// selector, a control such as a button as its observable element id.
fn painted(window: &mut gpui::VisualTestContext, name: &str) -> bool {
    center_of(window, name).is_some()
}

/// The bounds of the element carrying `name` as its debug selector, in the last frame painted.
fn bounds_of(
    window: &mut gpui::VisualTestContext,
    name: &str,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    window.debug_bounds(Box::leak(name.to_owned().into_boxed_str()))
}

/// The grade whose tile paints its focus ring, which is the grade the keyboard is on.
fn focused_grade(window: &mut gpui::VisualTestContext) -> Option<&'static str> {
    ["F", "T", "R"]
        .into_iter()
        .find(|key| bounds_of(window, &format!("cards-rate-{key}-focus")).is_some())
}

/// Paints until `done` holds, giving the graph's async work the chance to land.
fn wait_until(
    cx: &mut gpui::TestAppContext,
    window: &mut gpui::VisualTestContext,
    mut done: impl FnMut(&mut gpui::VisualTestContext) -> bool,
) -> bool {
    (0..60).any(|_| {
        window.run_until_parked();
        cx.run_until_parked();
        paint(window);
        done(window)
    })
}

/// Whether the control called `id` holds the keyboard focus in the last frame painted.
fn button_focused(window: &mut gpui::VisualTestContext, id: &str) -> bool {
    window.update(|window, _| {
        gpui_base::test_support::find(window, &[], &ElementId::Name(id.into()))
            .is_some_and(|found| found.focused() == Some(true))
    })
}

/// Presses Tab until the control called `id` holds the focus, and fails if thirty-two Tabs never
/// get there.
fn tab_to_button(window: &mut gpui::VisualTestContext, id: &str) {
    for _ in 0..32 {
        paint(window);
        if button_focused(window, id) {
            return;
        }
        window.simulate_keystrokes("tab");
        window.run_until_parked();
    }
    panic!("the {id} button was not reachable by keyboard");
}

/// Presses `key` down and up, the way the platform reports it: a control activates on the key up
/// that follows its key down, so a single `KeyDownEvent` cannot reach it.
fn press(window: &mut gpui::VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("a keystroke");
    window.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    window.simulate_event(gpui::KeyUpEvent { keystroke });
    window.run_until_parked();
}

/// Presses Tab until `key`'s tile carries the focus ring, the way a reader without a pointer
/// reaches a grade, and fails if thirty-two Tabs never get there. Tab only moves focus through a
/// [`gpui_component::Root`], so only rooted windows are driven here.
fn tab_to_grade(window: &mut gpui::VisualTestContext, key: &'static str) {
    for _ in 0..32 {
        paint(window);
        if focused_grade(window) == Some(key) {
            return;
        }
        window.simulate_keystrokes("tab");
        window.run_until_parked();
    }
    panic!("the {key} grade was not reachable by keyboard");
}

/// Clicks `step` once it is painted, waiting for the graph's async work to land.
fn click_when_painted(
    cx: &mut gpui::TestAppContext,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
    step: &str,
) {
    let center = (0..60)
        .find_map(|_| {
            window.run_until_parked();
            cx.run_until_parked();
            draw(view, window);
            center_of(window, step)
        })
        .unwrap_or_else(|| panic!("{step} never appeared"));
    window.simulate_click(center, Modifiers::default());
    window.run_until_parked();
}

/// Clicks `step` in a rooted window once it is painted.
fn click_when_painted_rooted(
    cx: &mut gpui::TestAppContext,
    window: &mut gpui::VisualTestContext,
    step: &str,
) {
    let center = (0..60)
        .find_map(|_| {
            window.run_until_parked();
            cx.run_until_parked();
            paint(window);
            center_of(window, step)
        })
        .unwrap_or_else(|| panic!("{step} never appeared"));
    window.simulate_click(center, Modifiers::default());
    window.run_until_parked();
}

/// A graph with `source`'s due cards, opened on the review page with the first answer showing.
fn open_revealed(
    cx: &mut gpui::TestAppContext,
    source: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    let (tmp, view, mut window) = open_graph(cx, source);
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_cards(cx));
    });
    for step in ["nav-cards", "cards-start", "cards-show-answer"] {
        click_when_painted(cx, &view, &mut window, step);
    }
    (tmp, view, window)
}

/// A graph with one due card, opened on the review page with its answer showing.
fn open_revealed_card(
    cx: &mut gpui::TestAppContext,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    open_revealed(cx, "- Parent\n  - Prompt #card\n    - Answer\n")
}

/// A rooted window on the cards list, before any review has started: the only window where Tab
/// moves focus.
fn open_cards_rooted(
    cx: &mut gpui::TestAppContext,
    source: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    let (tmp, view, mut window) = open_rooted_graph(cx, source);
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_cards(cx));
    });
    click_when_painted_rooted(cx, &mut window, "nav-cards");
    assert!(
        wait_until(cx, &mut window, |window| painted(window, "cards-start")),
        "the card list never rendered"
    );
    (tmp, view, window)
}

/// The element names of the cards a graph holds, as the page gives them to its rows.
fn listed_card_names(window: &mut gpui::VisualTestContext, view: &Entity<TodoApp>) -> Vec<String> {
    window.update(|_, cx| {
        view.update(cx, |app, _| {
            let now = app.card_time();
            app.store
                .as_mut()
                .expect("the test graph is open")
                .cards(&now)
                .expect("the cards read")
                .cards
                .iter()
                .map(crate::ui::cards::card_name)
                .collect()
        })
    })
}

#[gpui::test]
fn every_grade_is_an_equal_tile_that_carries_its_own_date(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_revealed_card(cx);

    draw(&view, &mut window);
    let tiles = ["cards-rate-F", "cards-rate-T", "cards-rate-R"].map(|key| {
        window
            .debug_bounds(key)
            .unwrap_or_else(|| panic!("{key} has no tile"))
    });
    let widths: Vec<f32> = tiles
        .iter()
        .map(|tile| f32::from(tile.size.width))
        .collect();
    assert!(
        widths
            .windows(2)
            .all(|pair| (pair[0] - pair[1]).abs() < 0.5),
        "grades should be equal tiles, got {widths:?}"
    );
    assert!(
        tiles
            .windows(2)
            .all(|pair| pair[0].origin.y == pair[1].origin.y),
        "grades should sit on one row"
    );

    // The date belongs to the grade that buys it: it sits inside that grade's tile, not in a row
    // underneath where the association has to be guessed.
    let previews = ["cards-preview-F", "cards-preview-T", "cards-preview-R"].map(|key| {
        window
            .debug_bounds(key)
            .unwrap_or_else(|| panic!("{key} has no preview"))
    });
    for (tile, preview) in tiles.iter().zip(previews.iter()) {
        assert!(
            preview.origin.x >= tile.origin.x
                && preview.origin.y >= tile.origin.y
                && preview.origin.x + preview.size.width <= tile.origin.x + tile.size.width
                && preview.origin.y + preview.size.height <= tile.origin.y + tile.size.height,
            "the preview {preview:?} should sit inside its tile {tile:?}"
        );
    }
}

#[gpui::test]
fn tabbing_to_a_grade_and_pressing_enter_rates_the_card(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_cards_rooted(
        cx,
        "- Parent\n  - Prompt #card\n    - Answer\n  - Second #card\n    - Other answer\n",
    );

    // The whole review is driven from the keyboard, the way a reader without a pointer runs it:
    // start it, show the answer, grade it, and never reach for the page in between.
    tab_to_button(&mut window, "cards-start");
    press(&mut window, "enter");
    let started = wait_until(cx, &mut window, |window| {
        painted(window, "cards-show-answer")
    });
    assert!(started, "Enter on the start button should open the review");
    // The start button left the page with the focus it had, so the review must take it, or Tab
    // and the surface's own shortcuts stop answering.
    assert!(
        button_focused(&mut window, "cards-show-answer"),
        "the review should take the keyboard from the start button"
    );

    press(&mut window, "enter");
    assert!(
        wait_until(cx, &mut window, |window| painted(window, "cards-rate-F")),
        "Enter on the answer button should reveal the answer"
    );

    // Tab walks the grades in the order they are read: F, then T, then R.
    tab_to_grade(&mut window, "F");
    for expected in ["T", "R"] {
        window.simulate_keystrokes("tab");
        window.run_until_parked();
        paint(&mut window);
        assert_eq!(
            focused_grade(&mut window),
            Some(expected),
            "Tab should move F → T → R"
        );
    }

    // Enter on the focused grade rates the card the way a click does, and the queue moves on to
    // the next card with its answer still hidden. The grade that answered is R, so the review
    // records the score only R can give.
    press(&mut window, "enter");
    let advanced = wait_until_saved(cx, &view, &mut window, |app| {
        app.review_in_front()
            .is_some_and(|card| card.front != "Prompt #card")
            && !app.review_saving()
    });
    assert!(
        advanced,
        "Enter on a grade should rate the card and move to the next"
    );
    paint(&mut window);
    paint(&mut window);
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        reviewed.contains("card-last-score:: 5"),
        "Enter should have chosen the focused R grade, got:\n{reviewed}"
    );
    assert!(
        button_focused(&mut window, "cards-show-answer"),
        "the keyboard should land on the next answer's button, not a control that is gone"
    );

    // That grade's tile left the page holding the focus. Pressing S right away must still reach
    // the surface's own listener, which only holds if the keyboard landed on a control that
    // stayed on screen: without it the window falls back to the outer root and S does nothing.
    window.simulate_keystrokes("s");
    let revealed = wait_until(cx, &mut window, |window| painted(window, "cards-rate-F"));
    assert!(
        revealed,
        "S should reveal the next answer without clicking or tabbing back into the page"
    );

    // Space activates too: reach the second answer's first grade and press it.
    tab_to_grade(&mut window, "F");
    press(&mut window, "space");
    let finished = wait_until_saved(cx, &view, &mut window, |app| {
        app.review_in_front().is_none()
    });
    assert!(
        finished,
        "Space on a grade should rate the last card and finish the review"
    );
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert_eq!(
        reviewed.matches("card-last-score:: 1").count(),
        1,
        "Space should have chosen the focused F grade, got:\n{reviewed}"
    );
    assert_eq!(
        reviewed.matches("card-last-score:: 5").count(),
        1,
        "both cards should carry one review each, got:\n{reviewed}"
    );

    // The queue is finished and its last tile left with the focus. The keyboard should now sit on
    // Back, which is what keeps the surface's Escape answering.
    window.simulate_keystrokes("escape");
    let closed = wait_until(cx, &mut window, |window| !painted(window, "cards-page"));
    assert!(
        closed,
        "Escape should still leave the cards page after the last grade saved"
    );
}

#[gpui::test]
fn two_cards_under_one_parent_name_their_trails_apart(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_rooted_graph(
        cx,
        "- Linked parent\n  - Alpha #card\n    - One\n  - Beta #card\n    - Two\n",
    );
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_cards(cx));
    });
    click_when_painted_rooted(cx, &mut window, "nav-cards");
    let listed = wait_until(cx, &mut window, |window| painted(window, "cards-start"));
    assert!(listed, "the card list never rendered");

    let names = listed_card_names(&mut window, &view);
    assert_eq!(names.len(), 2, "both cards should be listed");
    assert_ne!(
        names[0], names[1],
        "two cards must not share the name their row is drawn under"
    );

    // Both trails name the same page and the same linked parent, which is exactly what used to
    // give the two rows one accessibility node id.
    let mut rows = Vec::new();
    for name in &names {
        let row = bounds_of(&mut window, name)
            .unwrap_or_else(|| panic!("the row named {name} was not drawn"));
        rows.push(row);
        for index in 0..2 {
            let segment = format!("{name}-source-{index}");
            assert!(
                bounds_of(&mut window, &segment).is_some(),
                "the trail segment {segment} was not drawn"
            );
        }
    }
    assert_ne!(
        rows[0].origin.y, rows[1].origin.y,
        "each card should get its own row"
    );
}

#[gpui::test]
fn a_fenced_answer_draws_on_a_code_surface(cx: &mut gpui::TestAppContext) {
    let (_graph, view, mut window) = open_revealed(
        cx,
        concat!(
            "- Parent\n",
            "  - Prompt #card\n",
            "    - Here is the name:\n",
            "      ```js\n",
            "      const name = `Ada`;\n",
            "      ```\n",
        ),
    );
    draw(&view, &mut window);
    assert!(
        window.debug_bounds("block-code").is_some(),
        "the answer draws its fence as code instead of inline Markdown"
    );
}

/// Paints until `done` holds, giving the card service's own thread the time to answer: a grade is
/// saved off the test's thread, so nothing inside it can wait for that answer.
fn wait_until_saved(
    cx: &mut gpui::TestAppContext,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
    mut done: impl FnMut(&TodoApp) -> bool,
) -> bool {
    (0..400).any(|_| {
        window.run_until_parked();
        cx.run_until_parked();
        draw(view, window);
        if cx.update(|cx| done(view.read(cx))) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        false
    })
}

/// Rewrites the card's page the way another editor would and pushes the reload through the
/// refresh path, without drawing, so the reader's review keeps the page it was on.
fn edit_page_outside(
    tmp: &tempfile::TempDir,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
    source: &str,
) {
    std::fs::write(page_path(tmp), source).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.refresh(
                watch::FileChanges {
                    full: false,
                    paths: [std::path::PathBuf::from("pages/Tasks.md")].into(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
}

#[gpui::test]
fn an_external_page_edit_does_not_lock_the_review_in_a_stale_version(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_revealed(
        cx,
        "- Prompt #card\n  - Answer\n- Second #card\n  - Other\n",
    );
    // Another editor appends a note to the page while the answer is on screen. The page's bytes
    // move; the card the reader is looking at does not.
    let edited = "- Prompt #card\n  - Answer\n- Second #card\n  - Other\n- A note from Logseq\n";
    edit_page_outside(&graph, &view, &mut window, edited);

    // The grade is refused against the bytes the review was read from. The card's text is the
    // same, so the review matches it to the page as it is now and sends the grade again.
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let advanced = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 1
    });
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        advanced && reviewed.contains("card-last-score:: 5"),
        "the grade should save against the page as it is now, got:\n{reviewed}"
    );
    assert_eq!(
        reviewed.matches("card-last-score").count(),
        1,
        "only the card the reader graded should be saved, got:\n{reviewed}"
    );
    assert!(
        reviewed.contains("A note from Logseq"),
        "the review must not drop the other editor's change, got:\n{reviewed}"
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).review_in_front().map(|card| card.front)),
        Some("Second #card".to_owned()),
        "the review should move on to the next card"
    );
}

/// A graph whose tasks page holds `source` and whose second page holds `other`, opened on the
/// review page with the first answer showing.
fn open_revealed_over_pages(
    cx: &mut gpui::TestAppContext,
    source: &str,
    other: &str,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    let (tmp, view, mut window) = open_graph(cx, source);
    std::fs::write(graph_root(&tmp).join("pages/Other.md"), other).unwrap();
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.refresh(watch::FileChanges::everything(), cx)
        });
    });
    assert!(wait_until_saved(cx, &view, &mut window, |app| !app.busy_for_test()));
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_cards(cx));
    });
    assert!(wait_until_saved(cx, &view, &mut window, |app| !app.busy_for_test()));
    for step in ["nav-cards", "cards-start", "cards-show-answer"] {
        click_when_painted(cx, &view, &mut window, step);
    }
    (tmp, view, window)
}

#[gpui::test]
fn a_swapped_page_grades_the_card_the_reader_read(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_revealed(cx, "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n");
    // Another editor moves Beta above Alpha: the block at Alpha's old path is now Beta.
    edit_page_outside(
        &graph,
        &view,
        &mut window,
        "- Beta #card\n  - B1\n- Alpha #card\n  - A1\n",
    );

    // The reader was on Alpha; grading it must save Alpha, not the block that took its place.
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let advanced = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 1
    });
    assert!(advanced, "the grade should save and the review move on");
    assert_eq!(
        cx.update(|cx| view.read(cx).review_in_front().map(|card| card.front)),
        Some("Beta #card".to_owned()),
        "the next card should be Beta"
    );
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    let (beta, alpha) = reviewed
        .split_once("- Alpha #card")
        .expect("Alpha is still on the page");
    assert!(
        alpha.contains("card-last-score:: 5"),
        "Alpha is the card the reader graded, got:\n{reviewed}"
    );
    assert!(
        !beta.contains("card-last-score"),
        "Beta must not be graded in Alpha's place, got:\n{reviewed}"
    );

    // The next card is Beta, and grading it saves Beta against Beta's own block.
    click_when_painted_rooted(cx, &mut window, "cards-show-answer");
    click_when_painted_rooted(cx, &mut window, "cards-rate-F");
    let finished = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 0
    });
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(finished, "the review should finish after Beta is graded");
    let (beta, alpha) = reviewed
        .split_once("- Alpha #card")
        .expect("Alpha is still on the page");
    assert!(
        beta.contains("card-last-score:: 1"),
        "Beta should get the F grade, got:\n{reviewed}"
    );
    assert!(
        alpha.contains("card-last-score:: 5"),
        "Alpha should keep its R grade, got:\n{reviewed}"
    );
}

#[gpui::test]
fn an_answer_edited_in_place_is_read_again_before_it_is_graded(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_revealed(cx, "- Prompt #card\n  - Answer\n");
    // Another editor rewrites the answer under the prompt the reader was reading.
    edit_page_outside(
        &graph,
        &view,
        &mut window,
        "- Prompt #card\n  - Answer, revised\n",
    );

    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let reread = wait_until_saved(cx, &view, &mut window, |app| {
        app.review_note_shown() && !app.review_saving()
    });
    assert!(
        reread,
        "the card should come back with the note that its text changed"
    );
    draw(&view, &mut window);
    assert!(
        painted(&mut window, "cards-show-answer") && !painted(&mut window, "cards-rate-R"),
        "the card should be back at its prompt until the reader shows the answer again"
    );
    assert!(
        !std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("card-last-score"),
        "nothing may be saved for a card the reader has not read again"
    );

    // Show the answer again: it is the revised text, and only then can the card be graded.
    click_when_painted_rooted(cx, &mut window, "cards-show-answer");
    draw(&view, &mut window);
    assert!(
        painted(&mut window, "cards-rate-F"),
        "showing the answer should offer the grades again"
    );
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let saved = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 0
    });
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        saved && reviewed.contains("card-last-score:: 5"),
        "the revised card should save against the page as it is now, got:\n{reviewed}"
    );
    assert!(
        reviewed.contains("Answer, revised"),
        "the other editor's text must survive, got:\n{reviewed}"
    );
}

#[gpui::test]
fn a_deleted_card_leaves_the_queue_and_the_next_card_comes_forward(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_revealed(cx, "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n");
    // Another editor deletes the card the reader was on.
    edit_page_outside(&graph, &view, &mut window, "- Beta #card\n  - B1\n");

    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let moved_on = wait_until_saved(cx, &view, &mut window, |app| {
        app.review_note_shown() && !app.review_saving()
    });
    assert!(
        moved_on,
        "the review should come forward to the next card with a note"
    );
    draw(&view, &mut window);
    assert!(
        painted(&mut window, "cards-show-answer") && !painted(&mut window, "cards-rate-R"),
        "the next card should be back at its prompt"
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).review_in_front().map(|card| card.front)),
        Some("Beta #card".to_owned()),
        "the next card should be Beta"
    );
    assert_eq!(cx.update(|cx| view.read(cx).queue_len()), 1);
    assert!(
        !std::fs::read_to_string(page_path(&graph))
            .unwrap()
            .contains("card-last-score"),
        "the deleted card cannot be graded"
    );

    click_when_painted_rooted(cx, &mut window, "cards-show-answer");
    click_when_painted_rooted(cx, &mut window, "cards-rate-F");
    let finished = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 0
    });
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(finished, "the review should finish after Beta is graded");
    assert!(
        reviewed.contains("card-last-score:: 1"),
        "Beta should get the F grade, got:\n{reviewed}"
    );
}

#[gpui::test]
fn a_deleted_only_card_ends_the_review(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_revealed(cx, "- Prompt #card\n  - Answer\n");
    edit_page_outside(&graph, &view, &mut window, "- A note from Logseq\n");

    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let done = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 0
    });
    assert!(done, "the review should end when its last card is gone");
    draw(&view, &mut window);
    assert!(
        !painted(&mut window, "cards-rate-F") && !painted(&mut window, "cards-error"),
        "the review should end cleanly, without a stale card or an error"
    );
}

#[gpui::test]
fn a_card_graded_elsewhere_leaves_the_queue_instead_of_being_graded_twice(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) =
        open_revealed_over_pages(cx, "- Alpha #card\n  - A1\n", "- Beta #card\n  - B1\n");
    assert_eq!(cx.update(|cx| view.read(cx).queue_len()), 2);
    let front = cx.update(|cx| view.read(cx).review_in_front().expect("a card in front"));
    let other_page = graph_root(&graph).join("pages/Other.md");
    let (graded_elsewhere, graded_page, graded_relative, front_page) =
        if front.front.contains("Alpha") {
            (
                "Beta",
                other_page.clone(),
                "pages/Other.md",
                page_path(&graph),
            )
        } else {
            (
                "Alpha",
                page_path(&graph),
                "pages/Tasks.md",
                other_page.clone(),
            )
        };

    // Logseq grades the other card while this review is open.
    let now = cx.update(|cx| view.read(cx).card_time());
    let mut outside =
        TaskStore::open_at(&graph_root(&graph), &graph.path().join("outside.sqlite")).unwrap();
    let other = outside
        .cards(&now)
        .unwrap()
        .cards
        .into_iter()
        .find(|card| card.front.contains(graded_elsewhere))
        .expect("the other card is in the graph");
    outside.review_card(&other, 5, &now).unwrap();
    let graded = std::fs::read_to_string(&graded_page).unwrap();
    assert!(graded.contains("card-last-score:: 5"));

    // The watcher tells the app about the other page.
    window.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.refresh(
                watch::FileChanges {
                    full: false,
                    paths: [std::path::PathBuf::from(graded_relative)].into(),
                    ..Default::default()
                },
                cx,
            )
        });
    });
    assert!(wait_until_saved(cx, &view, &mut window, |app| !app.busy_for_test()));

    // The reader grades the card in front. The other card has been graded already, so it leaves
    // the queue instead of coming up again with its schedule advanced a second time.
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let finished = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 0
    });
    assert!(
        finished,
        "the review should end after the front card is graded"
    );
    assert_eq!(
        std::fs::read_to_string(&graded_page).unwrap(),
        graded,
        "the card Logseq graded must not be graded again"
    );
    assert!(
        std::fs::read_to_string(&front_page)
            .unwrap()
            .contains("card-last-score:: 5"),
        "the card the reader graded should be saved"
    );
}

#[gpui::test]
fn a_failed_grade_leaves_the_review_leaveable_and_retryable(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_revealed(cx, "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n");
    let page = page_path(&graph);
    let source = std::fs::read_to_string(&page).unwrap();

    // The page is gone before the grade reaches the graph: a failure that is not a version
    // conflict, and that nothing can be saved against.
    std::fs::remove_file(&page).unwrap();
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let failed = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test()
    });
    assert!(failed, "the failed grade should settle");
    draw(&view, &mut window);
    assert!(
        painted(&mut window, "cards-error"),
        "the failure should be shown"
    );
    assert!(
        painted(&mut window, "cards-rate-F"),
        "the card should stay with its answer showing"
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).queue_len()),
        2,
        "the card should stay in the queue"
    );

    // The reader can leave instead of being locked in.
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.surface_key_down(&escape_key(), window, cx)
        });
    });
    assert!(
        cx.update(|cx| !view.read(cx).cards.in_review()),
        "Escape should leave the review after a failed grade"
    );

    // With the page back, the reader can start again and grade the card.
    std::fs::write(&page, &source).unwrap();
    click_when_painted_rooted(cx, &mut window, "cards-start");
    click_when_painted_rooted(cx, &mut window, "cards-show-answer");
    click_when_painted_rooted(cx, &mut window, "cards-rate-R");
    let saved = wait_until_saved(cx, &view, &mut window, |app| {
        !app.review_saving() && !app.busy_for_test() && app.queue_len() == 1
    });
    let reviewed = std::fs::read_to_string(&page).unwrap();
    assert!(
        saved && reviewed.contains("card-last-score:: 5"),
        "the reader should be able to grade again after a failure, got:\n{reviewed}"
    );
}

#[gpui::test]
fn a_deck_reload_during_a_review_is_there_when_the_reader_comes_back(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) = open_revealed(cx, "- Alpha #card\n  - A1\n");
    assert_eq!(cx.update(|cx| view.read(cx).queue_len()), 1);

    // Logseq adds a due card while the review is open, and the watcher tells the app.
    edit_page_outside(
        &graph,
        &view,
        &mut window,
        "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n",
    );
    assert!(
        wait_until_saved(cx, &view, &mut window, |app| {
            !app.busy_for_test() && app.deck_len_for_test() == 2
        }),
        "the reload should land in the deck behind the review"
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).queue_len()),
        1,
        "the reload must not reach into the review's own queue"
    );

    // Back to the list, then start again: the card added in Logseq is there.
    click_when_painted_rooted(cx, &mut window, "cards-back");
    assert!(wait_until_saved(cx, &view, &mut window, |app| {
        !app.cards.in_review() && !app.busy_for_test()
    }));
    click_when_painted_rooted(cx, &mut window, "cards-start");
    assert_eq!(
        cx.update(|cx| view.read(cx).queue_len()),
        2,
        "the new review should include the card added in Logseq"
    );
}

#[gpui::test]
fn a_deck_read_lands_behind_a_review_without_moving_it(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) = open_revealed(
        cx,
        "- Prompt #card\n  - Answer\n- Second #card\n  - Other\n",
    );
    let front = window.update(|_, cx| view.read(cx).review_in_front().unwrap());
    edit_page_outside(
        &graph,
        &view,
        &mut window,
        "- Prompt #card\n  - Answer\n- Second #card\n  - Other\n- A note from Logseq\n",
    );

    // The reload the watcher queued reaches the worker while the review is on screen: the deck
    // behind it is stale the moment it lands, and a read is not a grade, so the review keeps the
    // page it was on.
    let loaded = wait_until_saved(cx, &view, &mut window, |app| !app.busy_for_test());
    assert!(loaded, "the reload never came home");
    assert_eq!(
        window
            .update(|_, cx| view.read(cx).review_in_front().map(|card| card.path))
            .as_ref(),
        Some(&front.path),
        "a deck read must leave the card the reader is on where it is"
    );
    assert!(
        !window.update(|_, cx| view.read(cx).review_saving()),
        "a deck read is not a grade"
    );
}

/// Starts a review of two cards and presses R on the first answer with its save queued but not
/// started: the review is then waiting on a save that has not come back, without any window work
/// being parked on the queue.
fn grade_with_the_save_in_flight(
    cx: &mut gpui::TestAppContext,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
) {
    for step in ["cards-start", "cards-show-answer"] {
        click_when_painted_rooted(cx, window, step);
    }
    window.update(|_, cx| {
        view.update(cx, |app, _| app.grade_in_background_for_test());
    });
}

/// The Escape key as the platform reports it.
fn escape_key() -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("escape").expect("a keystroke"),
        is_held: false,
        prefer_character_input: false,
    }
}

/// Lets the queued grade run and parks the window until the review has settled.
fn release_and_settle(
    cx: &mut gpui::TestAppContext,
    view: &Entity<TodoApp>,
    window: &mut gpui::VisualTestContext,
) {
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.pump(cx));
    });
    let settled = wait_until_saved(cx, view, window, |app| {
        !app.review_saving() && !app.busy_for_test()
    });
    assert!(settled, "the grade never came home");
}

#[gpui::test]
fn escape_while_a_grade_is_in_flight_does_not_exit_the_review(cx: &mut gpui::TestAppContext) {
    let (graph, view, mut window) =
        open_cards_rooted(cx, "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n");
    grade_with_the_save_in_flight(cx, &view, &mut window);

    // The Back button is disabled at this moment, and Escape has to answer the same way.
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.surface_key_down(&escape_key(), window, cx)
        });
    });
    assert!(
        window.update(|_, cx| view.read(cx).cards_on_screen() == Some(Surface::Cards)),
        "Escape must not leave a review whose grade is still on its way"
    );
    assert!(
        window.update(|_, cx| view.read(cx).cards.in_review()),
        "the review must still be there to hand the keyboard back to"
    );
    assert!(
        cx.update(|cx| view.read(cx).review_saving()),
        "the grade is still the one the review is waiting on"
    );

    // Once the save is home, Escape leaves the way it always does.
    release_and_settle(cx, &view, &mut window);
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.surface_key_down(&escape_key(), window, cx)
        });
    });
    assert!(
        window.update(|_, cx| !view.read(cx).cards.in_review()),
        "Escape should leave the review once nothing is being saved"
    );
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        reviewed.contains("card-last-score:: 5"),
        "the grade that was in flight should have been saved, got:\n{reviewed}"
    );
}

#[gpui::test]
fn a_review_started_after_a_grade_in_flight_keeps_its_own_first_card(
    cx: &mut gpui::TestAppContext,
) {
    let (graph, view, mut window) =
        open_cards_rooted(cx, "- Alpha #card\n  - A1\n- Beta #card\n  - B1\n");
    grade_with_the_save_in_flight(cx, &view, &mut window);
    // Whatever other path closes the page, the review that comes back is a new one.
    window.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.close_surface(window, cx);
            app.open_cards_for_test(window, cx);
            app.start_review_for_test(window, cx);
        });
    });
    assert!(
        cx.update(|cx| view.read(cx).cards.in_review()),
        "the second review should have started"
    );

    // The save from the review the reader left comes home now. It must not take the card this
    // review started on.
    release_and_settle(cx, &view, &mut window);
    assert!(
        cx.update(|cx| view.read(cx).review_in_front().is_some()),
        "the new review's first card must still be there"
    );
    assert_eq!(
        cx.update(|cx| view.read(cx).queue_len()),
        2,
        "the new review should still have both of its cards"
    );
    let reviewed = std::fs::read_to_string(page_path(&graph)).unwrap();
    assert!(
        reviewed.contains("card-last-score:: 5"),
        "the grade that was in flight should have been saved, got:\n{reviewed}"
    );
}
