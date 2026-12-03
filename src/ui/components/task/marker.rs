use gpui::{
    Animation, AnimationExt as _, App, FontWeight, IntoElement, RenderOnce, Window, div,
    prelude::*, px, rgb,
};
use logseq_graph::domain::{Priority, TaskMarker};
use logseq_todo::{presentation::work_status, tasks::status_group};

use super::TaskAction;
use crate::ui::events::EventHandler;
use crate::ui::motion::STATUS_ANIMATION;
use crate::ui::theme::{Palette, mix, mixed_color};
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
        let ring = self
            .priority
            .map_or(mixed_color(p.canvas, p.muted, 0.5), |priority| {
                p.priority(priority)
            });
        let checked = p.green;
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

/// The Logseq marker pill (`TODO`, `DOING`, ...); clicking it toggles between TODO and DOING.
/// `before` animates the tone change from a previous status.
#[derive(IntoElement)]
pub(super) struct StatusPill {
    pub status: TaskMarker,
    pub before: Option<TaskMarker>,
    pub enabled: bool,
    pub palette: Palette,
    pub on_change: EventHandler<TaskAction>,
}

impl RenderOnce for StatusPill {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (p, status) = (self.palette, self.status);
        let pill = div()
            .id("row-status")
            .mt(px(2.))
            .flex_shrink_0()
            .rounded(px(4.))
            .border_1()
            .px(px(5.))
            .line_height(px(17.))
            .text_size(px(10.))
            .bg(rgb(mixed_color(p.canvas, p.status(status), 0.1)))
            .font_family("monospace")
            .font_weight(FontWeight::SEMIBOLD)
            .when(status == TaskMarker::Later, |el| el.border_dashed())
            .when(status == TaskMarker::Now, |el| {
                el.bg(rgb(mixed_color(p.canvas, p.blue, 0.1)))
            })
            .when(status_group(status) == TaskMarker::Canceled, |el| {
                el.line_through()
            })
            .child(status.as_str())
            .when_some(work_status(status).filter(|_| self.enabled), |el, next| {
                el.cursor_pointer()
                    .hover(move |el| el.bg(rgb(p.hover)))
                    .on_click(self.on_change.listener(TaskAction::Status(next)))
            });
        let tone = p.status(status);
        let border = p.pill_border(status);
        if let Some(before) = self.before {
            let previous = p.status(before);
            let previous_border = p.pill_border(before);
            pill.with_animation(
                "pill-tone",
                Animation::new(STATUS_ANIMATION).with_easing(ease_out),
                move |el, delta| {
                    el.border_color(mix(previous_border, border, delta))
                        .text_color(mix(previous, tone, delta))
                },
            )
            .into_any_element()
        } else {
            pill.border_color(rgb(border))
                .text_color(rgb(tone))
                .into_any_element()
        }
    }
}
