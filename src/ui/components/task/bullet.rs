//! One bullet of the outline: hover controls, a marker and a body.
//!
//! A task row and a note nested under it are the same bullet with a different marker and body, so
//! the two cannot drift apart: the indent, the hover reveal and the click target are decided once,
//! here.

use gpui::{
    AnyElement, App, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
    rgb,
};

use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// How far one outline level steps in. A nested task and a nested note step in by the same amount.
pub(super) const STEP: f32 = 26.;

/// The controls at the head of a bullet, revealed while the pointer is over it: `⋯` enters the
/// task, the chevron folds the bullets under it.
#[derive(IntoElement)]
pub(super) struct BulletFront {
    pub group: SharedString,
    /// `⋯`: open the task this bullet belongs to.
    pub open: Option<AnyElement>,
    /// The fold toggle, drawn only for a bullet that has something to fold.
    pub fold: Option<AnyElement>,
}

impl RenderOnce for BulletFront {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .w(px(28.))
            .h(px(20.))
            .mt(Tokens::SPACE_2)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(Tokens::SPACE_2)
            // Hidden, not removed: the layout keeps its column and the controls keep their hit
            // boxes, so the row does not shift when the pointer arrives.
            .opacity(0.)
            .group_hover(self.group, |style| style.opacity(1.))
            .children(self.open)
            .children(self.fold)
    }
}

/// One line of the outline. The marker column is the same width for a task circle and a note dot,
/// so text lines up down the whole outline.
#[derive(IntoElement)]
pub(super) struct Bullet {
    pub id: ElementId,
    /// The bounds key the layout tests read.
    pub debug: String,
    /// Indent steps to the left of this bullet's siblings.
    pub depth: usize,
    /// The hover group: a bullet reveals only its own controls.
    pub group: SharedString,
    /// Vertical padding; a task row breathes more than a nested note.
    pub padding: f32,
    pub selected: bool,
    pub palette: Palette,
    pub front: BulletFront,
    pub marker: AnyElement,
    pub body: AnyElement,
    /// The row background click: entering the task.
    pub on_click: Option<EventHandler<()>>,
}

impl RenderOnce for Bullet {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected;
        let debug = self.debug;
        div()
            .id(self.id)
            .debug_selector(move || debug)
            .group(self.group)
            .ml(px(self.depth as f32 * STEP))
            .rounded(Tokens::RADIUS_LG)
            .px(Tokens::SPACE_12)
            .py(px(self.padding))
            .when(selected, |el| el.bg(rgb(p.selected)))
            .hover(move |el| el.bg(rgb(if selected { p.selected } else { p.hover })))
            .when_some(self.on_click, |el, on_click| {
                el.cursor_pointer().on_click(on_click.listener(()))
            })
            .flex()
            .items_start()
            .gap(px(8.))
            .child(self.front)
            .child(
                div()
                    .w(px(18.))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .child(self.marker),
            )
            .child(div().flex_1().min_w_0().child(self.body))
    }
}
