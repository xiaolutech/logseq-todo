//! The card review page: what a reader compares before choosing a grade.

use gpui::{ElementId, IntoElement as _, Modifiers, point, size};

use super::*;

fn draw(view: &Entity<TodoApp>, window: &mut gpui::VisualTestContext) {
    window.draw(point(px(0.), px(0.)), size(px(1120.), px(740.)), |_, _| {
        view.clone().into_element()
    });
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

/// A graph with one due card, opened on the review page with its answer showing.
fn open_revealed_card(
    cx: &mut gpui::TestAppContext,
) -> (tempfile::TempDir, Entity<TodoApp>, gpui::VisualTestContext) {
    let (tmp, view, mut window) = open_graph(cx, "- Parent\n  - Prompt #card\n    - Answer\n");
    window.update(|_, cx| {
        view.update(cx, |app, cx| app.toggle_cards(cx));
    });
    for step in ["nav-cards", "cards-start", "cards-show-answer"] {
        let center = (0..60)
            .find_map(|_| {
                window.run_until_parked();
                cx.run_until_parked();
                draw(&view, &mut window);
                center_of(&mut window, step)
            })
            .unwrap_or_else(|| panic!("{step} never appeared"));
        window.simulate_click(center, Modifiers::default());
        window.run_until_parked();
    }
    (tmp, view, window)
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
