use gpui::{
    App, FontWeight, IntoElement, Pixels, RenderOnce, SharedString, Window, div, prelude::*, px,
    rgb,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::Priority;

use super::{
    TaskAction,
    menu::{left_aligned_button_content, priority_menu},
};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

pub(super) const PRIORITY_WIDTH: Pixels = px(24.);

/// The row's priority marker: a coloured flag and its letter, at the head of the title line.
/// The detail chip and the compact menu reuse the same marker, so a priority has one look.
pub(super) fn priority_flag(priority: Priority, palette: Palette) -> impl IntoElement + use<> {
    let tone = palette.priority(priority);
    div()
        .debug_selector(|| "priority-flag-content".into())
        .flex()
        .items_center()
        .justify_start()
        .flex_shrink_0()
        .gap(px(2.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tone))
        .child(glyph("icons/flag.svg", 10., tone))
        .child(priority.as_str())
}

/// The placeholder for a task with no priority: a dashed flag. Its trigger keeps the same
/// column as `priority_flag`, so titles line up whether or not a task has a priority.
pub(super) fn priority_ghost(palette: Palette) -> impl IntoElement + use<> {
    div()
        .debug_selector(|| "priority-flag-content".into())
        .flex()
        .items_center()
        .justify_start()
        .flex_shrink_0()
        .child(glyph("icons/flag-ghost.svg", 10., palette.faint))
}

/// The flag that leads a task's title; it opens the priority menu.
#[derive(IntoElement)]
pub(super) struct PriorityChip {
    pub priority: Priority,
    pub key: usize,
    pub enabled: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl RenderOnce for PriorityChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        priority_menu(
            Some(self.priority),
            Button::new("row-priority")
                .debug_selector(|| "task-priority".into())
                .ghost()
                .mt(px(4.))
                .h(px(20.))
                .w(PRIORITY_WIDTH)
                .px(px(0.))
                .child(left_aligned_button_content(priority_flag(
                    self.priority,
                    self.palette,
                )))
                .accessibility_label(format!(
                    "{} {}",
                    self.locale.text("priority"),
                    self.priority.as_str()
                ))
                .disabled(!self.enabled),
            self.key,
            self.locale,
            &self.on_change,
            window,
            cx,
        )
    }
}

/// How visible an empty priority slot is when nothing is hovered. It has to stay above zero: a
/// hover-only entrance is invisible to anyone scanning the list, and both GNOME's and KDE's HIG
/// forbid revealing an action that way. A light canvas mutes the same alpha much more than a dark
/// one, so the two themes get their own value rather than sharing one number.
const RESTING_GHOST_LIGHT: f32 = 0.25;
const RESTING_GHOST_DARK: f32 = 0.2;

/// The palette carries no dark flag, and the surface the ghost sits on is what decides how it
/// reads, so measure the canvas instead of asking the theme.
fn resting_ghost(palette: Palette) -> f32 {
    if luminance(palette.canvas) < 0.18 {
        RESTING_GHOST_DARK
    } else {
        RESTING_GHOST_LIGHT
    }
}

/// Relative luminance of a packed `0xRRGGBB` colour, as WCAG defines it.
fn luminance(color: u32) -> f32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f32 / 255.;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// The same slot for a task without a priority. It keeps its width and shows a faint dashed flag at
/// rest, brightens when the row is hovered or selected, and opens the same menu as a priority flag.
#[derive(IntoElement)]
pub(super) struct PriorityGhostChip {
    pub group: SharedString,
    pub key: usize,
    pub selected: bool,
    pub enabled: bool,
    pub locale: Locale,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl RenderOnce for PriorityGhostChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = format!(
            "{}: {}",
            self.locale.text("priority"),
            self.locale.text("no-priority")
        );
        priority_menu(
            None,
            Button::new("row-priority")
                .debug_selector(|| "task-priority-ghost".into())
                .ghost()
                .mt(px(4.))
                .h(px(20.))
                .w(PRIORITY_WIDTH)
                .px(px(0.))
                .opacity(if self.selected {
                    1.
                } else {
                    resting_ghost(self.palette)
                })
                .group_hover(self.group, |style| style.opacity(1.))
                .child(left_aligned_button_content(priority_ghost(self.palette)))
                .accessibility_label(label)
                .disabled(!self.enabled),
            self.key,
            self.locale,
            &self.on_change,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The empty slot has to read as "a priority could go here" without being mistaken for one, so
    /// it sits between invisible and a real flag — in both themes, whichever way the palette lands.
    #[test]
    fn the_empty_priority_slot_stays_visible_without_becoming_a_symbol() {
        for dark in [false, true] {
            let opacity = resting_ghost(Palette::new(dark));
            assert!(opacity > 0.05, "invisible at rest: {dark} -> {opacity}");
            assert!(
                opacity < 0.5,
                "reads as a flag at rest: {dark} -> {opacity}"
            );
        }
    }
}
