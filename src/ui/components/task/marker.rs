use gpui::{
    Animation, AnimationExt as _, App, FontWeight, IntoElement, Pixels, RenderOnce, Window, div,
    prelude::*, px, rgb,
};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{presentation::work_status, tasks::status_group};

use super::TaskAction;
use crate::ui::events::EventHandler;
use crate::ui::motion::STATUS_ANIMATION;
use crate::ui::theme::{Palette, Tokens, mix, mixed_color};
use crate::ui::widgets::{ease_out, glyph};

/// The completion circle: a ring tinted by priority that fills with a check when done. `before`
/// animates the change from a previous status.
#[derive(IntoElement)]
pub(super) struct StatusCircle {
    pub status: TaskMarker,
    pub priority: Option<Priority>,
    pub before: Option<TaskMarker>,
    pub enabled: bool,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl RenderOnce for StatusCircle {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let p = self.palette;
        let done = self.status == TaskMarker::Done;
        let circle = div()
            .id("complete")
            .debug_selector(|| "task-status-circle".into())
            .size(px(18.))
            .mt(px(3.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .text_xs()
            .text_color(rgb(p.canvas))
            .when(self.enabled, |el| {
                el.cursor_pointer()
                    .on_click(self.on_change.stopping_listener(TaskAction::Complete))
            });
        if status_group(self.status) == TaskMarker::Canceled {
            return circle
                .border_dashed()
                .border_color(rgb(p.muted))
                .child(glyph("icons/close.svg", 12., p.muted))
                .into_any_element();
        }
        let ring = self
            .priority
            .map_or(mixed_color(p.canvas, p.muted, 0.5), |priority| {
                p.priority(priority)
            });
        let checked = p.green;
        let circle = circle.when(
            self.status != TaskMarker::Done
                && work_status(self.status).is_some_and(|next| next == TaskMarker::Todo),
            |el| el.child(div().size(px(8.)).rounded_full().bg(rgb(ring))),
        );
        let check = |progress: f32| {
            div().w(px(12. * progress)).overflow_hidden().child(glyph(
                "icons/check.svg",
                12.,
                p.canvas,
            ))
        };
        if let Some(before) = self.before {
            let was_done = before == TaskMarker::Done;
            let amount = move |delta: f32| {
                if done {
                    delta
                } else if was_done {
                    1. - delta
                } else {
                    0.
                }
            };
            circle
                .child(check(0.).with_animation(
                    "check",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| el.w(px(12. * amount(delta))),
                ))
                .with_animation(
                    "ring",
                    Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                    move |el, delta| {
                        let amount = amount(delta);
                        el.border_color(mix(ring, checked, amount))
                            .bg(gpui::rgba(checked << 8 | (255. * amount) as u32))
                    },
                )
                .into_any_element()
        } else {
            circle
                .border_color(rgb(if done { checked } else { ring }))
                .when(done, |el| el.bg(rgb(checked)).child(check(1.)))
                .into_any_element()
        }
    }
}

/// The plain Logseq marker (`TODO`, `DOING`, ...); clicking toggles between TODO and DOING.
/// `before` animates the tone change from a previous status.
#[derive(IntoElement)]
pub(super) struct StatusPill {
    pub status: TaskMarker,
    pub before: Option<TaskMarker>,
    pub enabled: bool,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl StatusPill {
    const PADDING: Pixels = Tokens::SPACE_4;

    pub(super) fn width(window: &Window) -> Pixels {
        let mut text = window.text_style();
        text.font_weight = FontWeight::SEMIBOLD;
        TaskMarker::ALL
            .into_iter()
            .map(|marker| {
                let label = marker.as_str();
                window
                    .text_system()
                    .layout_line(label, Tokens::TEXT_TINY, &[text.to_run(label.len())], None)
                    .width
            })
            .max()
            .unwrap_or_default()
            .ceil()
            + (Self::PADDING + px(1.)) * 2.
    }
}

fn pill_tone(p: Palette, status: TaskMarker) -> u32 {
    match status_group(status) {
        TaskMarker::Done => p.green_ink,
        TaskMarker::Canceled => p.muted,
        _ => p.status(status),
    }
}

impl RenderOnce for StatusPill {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, status) = (self.palette, self.status);
        let tone = pill_tone(p, status);
        let pill = div()
            .id("row-status")
            .debug_selector(|| "task-status-pill".into())
            .mt(Tokens::SPACE_4)
            .w(Self::width(window))
            .flex_shrink_0()
            .h(px(17.))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(rgb(mixed_color(p.canvas, tone, 0.45)))
            .rounded_full()
            .px(Self::PADDING)
            .line_height(px(15.))
            .text_size(Tokens::TEXT_TINY)
            .font_weight(FontWeight::SEMIBOLD)
            .when(status == TaskMarker::Done, |el| {
                el.bg(mix(p.canvas, p.green, 0.14))
            })
            .when(status_group(status) == TaskMarker::Canceled, |el| {
                el.border_dashed()
            })
            .child(
                div()
                    .debug_selector(|| "task-status-label".into())
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(status.as_str()),
            )
            .when_some(work_status(status).filter(|_| self.enabled), |el, next| {
                el.cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)))
                    .on_click(self.on_change.stopping_listener(TaskAction::Status(next)))
            });
        if let Some(before) = self.before {
            let previous = pill_tone(p, before);
            pill.with_animation(
                "pill-tone",
                Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                move |el, delta| el.text_color(mix(previous, tone, delta)),
            )
            .into_any_element()
        } else {
            pill.text_color(rgb(tone)).into_any_element()
        }
    }
}
