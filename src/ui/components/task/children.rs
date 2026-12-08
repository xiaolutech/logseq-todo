use gpui::{
    App, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, rgb,
};
use logseq_todo::tasks::ChildBullet;

use super::block_text::BlockText;
use super::bullet::{Bullet, BulletFront, STEP};
use super::open::OpenTask;
use crate::locale::Locale;
use crate::ui::events::EventHandler;
use crate::ui::theme::{Palette, Tokens};

/// The notes nested under a task, drawn as bullets of their own so they share the task row's
/// indent, hover controls and hit boxes. Nested tasks have list rows of their own.
#[derive(IntoElement)]
pub(super) struct ChildPreview {
    /// The task row this preview hangs under; element ids and hover groups are derived from it.
    pub row: usize,
    pub children: Vec<ChildBullet>,
    pub compact: bool,
    pub locale: Locale,
    pub palette: Palette,
    /// `⋯` on a note enters the task that owns it.
    pub on_open: EventHandler<()>,
}

impl RenderOnce for ChildPreview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            row,
            children,
            compact,
            locale,
            palette: p,
            on_open,
        } = self;

        // Compact keeps the old two-direct-bullet budget; comfortable shows the whole outline.
        // The summary counts every bullet the preview leaves out, nested ones included.
        let mut shown_direct = 0usize;
        let mut hidden = 0usize;
        let mut visible = Vec::new();
        for child in children {
            if child.level() == 1 {
                if compact && shown_direct >= 2 {
                    hidden += 1;
                    continue;
                }
                shown_direct += 1;
            } else if compact {
                hidden += 1;
                continue;
            }
            visible.push(child);
        }

        let has_rows = !visible.is_empty();
        let lines = visible.into_iter().enumerate().map(|(index, child)| {
            let group: SharedString = format!("bullet-{row}-{index}").into();
            let marker = div()
                .size(px(5.))
                .mt(Tokens::SPACE_8)
                .rounded_full()
                .bg(rgb(p.faint));
            let text = div()
                .min_w_0()
                .text_size(Tokens::TEXT_DETAIL_SMALL)
                .line_height(px(21.))
                .text_color(rgb(p.muted))
                .child(BlockText {
                    id: ElementId::named_usize("task-child-text", index),
                    text: child.text().to_owned(),
                    clamp_prose: true,
                    locale,
                    palette: p,
                });
            Bullet {
                id: ElementId::Name(format!("task-child-{row}-{index}").into()),
                debug: format!("task-child-{index}"),
                // The row already sits at its own depth; a level-1 note is one step further in.
                depth: child.level() as usize,
                group: group.clone(),
                padding: 3.,
                selected: false,
                palette: p,
                front: BulletFront {
                    group,
                    open: Some(
                        OpenTask {
                            locale,
                            palette: p,
                            dots: true,
                            on_open: on_open.clone(),
                        }
                        .into_any_element(),
                    ),
                    // A note's own children are not foldable in the list, so it gets no chevron.
                    fold: None,
                },
                marker: marker.into_any_element(),
                body: text.into_any_element(),
                on_click: None,
            }
        });
        let more = (hidden > 0).then(|| {
            div()
                .ml(px(STEP))
                .pl(px(74.))
                .text_size(Tokens::TEXT_BODY)
                .line_height(px(18.))
                .text_color(rgb(p.faint))
                .child(locale.count("more-bullets", hidden))
        });
        div()
            .debug_selector(|| "task-children".into())
            .flex()
            .flex_col()
            .when(has_rows || hidden > 0, |el| el.pt(Tokens::SPACE_6))
            .children(lines)
            .children(more)
    }
}
