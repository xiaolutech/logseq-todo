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
    let (graph, _view, mut window) = open_cards_rooted(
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
    let advanced = wait_until(cx, &mut window, |window| {
        !painted(window, "cards-rate-F") && painted(window, "cards-show-answer")
    });
    assert!(
        advanced,
        "Enter on a grade should rate the card and move to the next"
    );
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
    let finished = wait_until(cx, &mut window, |window| {
        !painted(window, "cards-rate-F") && !painted(window, "cards-show-answer")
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
