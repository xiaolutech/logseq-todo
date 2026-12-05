use gpui::{
    App, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, rgb,
};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use logseq_graph::domain::Priority;

use super::{TaskAction, menu::priority_menu};
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::Palette;
use crate::ui::widgets::glyph;

/// The row's priority marker: a coloured flag and its letter, at the head of the title line.
/// The detail chip and the compact menu reuse the same marker, so a priority has one look.
pub(super) fn priority_flag(priority: Priority, palette: Palette) -> impl IntoElement + use<> {
    let tone = palette.priority(priority);
    div()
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

/// The placeholder for a task with no priority: a dashed flag and a dash. It keeps the same
/// column as `priority_flag`, so titles line up whether or not a task has a priority.
pub(super) fn priority_ghost(palette: Palette) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .justify_start()
        .flex_shrink_0()
        .gap(px(2.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(palette.faint))
        .child(glyph("icons/flag-ghost.svg", 10., palette.faint))
        .child("–")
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
                .w(px(24.))
                .px(px(0.))
                .child(priority_flag(self.priority, self.palette))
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

/// The same slot for a task without a priority. It stays hidden (but keeps its width) until the
/// row is hovered or selected, then opens the same menu so a priority can be added from the list.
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
                .w(px(24.))
                .px(px(0.))
                .opacity(if self.selected { 1. } else { 0. })
                .group_hover(self.group, |style| style.opacity(1.))
                .child(priority_ghost(self.palette))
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
