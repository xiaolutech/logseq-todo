use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Div, Font, FontFallbacks, MouseButton, Render, WeakEntity, Window,
    deferred, div, list, prelude::*, px, rgb,
};
use gpui_component::{
    Icon, InteractiveElementExt as _, Sizable,
    button::{Button, ButtonVariants},
    calendar::Date,
};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::{
    presentation::{TaskHierarchy, nest_task_groups, task_hierarchy},
    tasks::View,
};

use super::super::day::to_civil;
use super::super::{Group, TodoApp};
use super::{Entry, MACOS_TITLEBAR};
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::{button, glyph};

impl TodoApp {
    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self
            .editor
            .as_ref()
            .and_then(|editor| self.task_index(&editor.task));
        if std::mem::take(&mut self.sync_title)
            && let Some((editor, index)) = self.editor.as_ref().zip(index)
        {
            let title = self.tasks[index].editable_text();
            editor
                .input
                .update(cx, |input, cx| input.set_value(title, window, cx));
        }
        if std::mem::take(&mut self.sync_dates)
            && let Some((editor, index)) = self.editor.as_ref().zip(index)
        {
            let task = &self.tasks[index];
            for (picker, kind) in editor
                .dates
                .iter()
                .zip([PlanningKind::Scheduled, PlanningKind::Deadline])
            {
                let day = Date::Single(task.date(kind).map(to_civil));
                picker.update(cx, |picker, cx| {
                    if picker.date() != day {
                        picker.set_date(day, window, cx);
                    }
                });
            }
        }
    }

    fn prepare_entries(&mut self) -> (Vec<Entry>, usize, usize, HashMap<usize, TaskHierarchy>) {
        let mut entries = Vec::new();
        let groups = self.groups();
        let visible = groups
            .iter()
            .flat_map(|(_, tasks)| tasks.iter().copied())
            .collect::<Vec<_>>();
        let mut hierarchy = task_hierarchy(&self.tasks, &visible);
        let mut total = visible.len();
        let groups = if self.terminal_view() {
            for node in hierarchy.values_mut() {
                node.depth = 0;
                node.parent = None;
                node.children = 0;
            }
            groups
        } else {
            nest_task_groups(&self.tasks, groups, &hierarchy)
        };
        for (group, (section, tasks)) in groups.into_iter().enumerate() {
            entries.push(if section == Group::Activity {
                Entry::Activity {
                    known: self.activity.time(&self.tasks[tasks[0]]).is_some(),
                    gap: group != 0,
                }
            } else {
                Entry::Section {
                    section,
                    first: tasks[0],
                    count: tasks.len(),
                    gap: group != 0,
                }
            });
            entries.extend(
                tasks
                    .into_iter()
                    .filter(|index| self.subtask_visible(*index, &hierarchy))
                    .map(|index| Entry::Task { index }),
            );
        }
        let completed = self.completed_indices().collect::<Vec<_>>();
        let completed_count = completed.len();
        if !completed.is_empty() {
            entries.push(Entry::Completed(completed.len()));
            if self.show_completed {
                total += completed_count;
                let completed_hierarchy = task_hierarchy(&self.tasks, &completed);
                let groups =
                    nest_task_groups(&self.tasks, vec![((), completed)], &completed_hierarchy);
                hierarchy.extend(completed_hierarchy);
                entries.extend(
                    groups
                        .into_iter()
                        .flat_map(|(_, tasks)| tasks)
                        .filter(|index| self.subtask_visible(*index, &hierarchy))
                        .map(|index| Entry::Task { index }),
                );
            }
        }
        let len = entries.len() + 1;
        let old_len = self.entries.len() + 1;
        if let Some((mut offset, anchor)) = self.external_anchor.take() {
            // The anchor was captured from the old entries as a task id; find its new row.
            if let Some((id, section)) = anchor
                && let Some(index) = entries.iter().position(|entry| {
                    entry.anchor().is_some_and(|(index, entry_section)| {
                        entry_section == section && self.tasks[index].id() == &id
                    })
                })
            {
                offset.item_ix = index + 1;
            }
            self.list.splice(0..self.list.item_count(), len);
            self.list.scroll_to(offset);
        } else if self.list.item_count() != old_len {
            self.list.splice(0..self.list.item_count(), len);
        } else if self.entries != entries {
            let prefix = self
                .entries
                .iter()
                .zip(&entries)
                .take_while(|(old, new)| old == new)
                .count();
            let suffix = self.entries[prefix..]
                .iter()
                .rev()
                .zip(entries[prefix..].iter().rev())
                .take_while(|(old, new)| old == new)
                .count();
            self.list
                .splice(prefix + 1..old_len - suffix, len - prefix - suffix - 1);
        }
        self.entries.clone_from(&entries);
        (entries, total, completed_count, hierarchy)
    }

    fn subtask_visible(&self, index: usize, hierarchy: &HashMap<usize, TaskHierarchy>) -> bool {
        let mut parent = hierarchy[&index].parent;
        while let Some(index) = parent {
            if !self.list_expanded(self.tasks[index].id(), hierarchy[&index].depth) {
                return false;
            }
            parent = hierarchy[&index].parent;
        }
        true
    }

    pub(super) fn list_expanded(&self, id: &logseq_todo::tasks::TaskId, depth: usize) -> bool {
        self.list_expansion.get(id).copied().unwrap_or(depth == 0)
    }

    fn entry_row(
        &self,
        entry: Entry,
        hierarchy: TaskHierarchy,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.locale;
        match entry {
            Entry::Section {
                section,
                first,
                count,
                gap,
            } => div()
                .when(gap, |el| el.pt(Tokens::SPACE_10))
                .child(self.section_header(section, &self.tasks[first], count, p))
                .into_any_element(),
            Entry::Task { index } => self.task_row(index, hierarchy, p, cx),
            Entry::Completed(count) => div()
                .id("completed")
                .mt_6()
                .py_2()
                .px_3()
                .rounded(Tokens::RADIUS_MD)
                .text_color(rgb(p.faint))
                .text_xs()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_2()
                .child(glyph(
                    if self.show_completed {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    },
                    14.,
                    p.muted,
                ))
                .child(lang.count("completed-count", count))
                .hover(move |el| el.bg(rgb(p.hover)))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.toggle_completed(cx);
                }))
                .into_any_element(),
            Entry::Activity { known, gap } => div()
                .when(gap, |el| el.pt(px(22.)))
                .pb(Tokens::SPACE_6)
                .border_b_1()
                .border_color(rgb(p.line))
                .text_xs()
                .text_color(rgb(p.muted))
                .child(if known {
                    lang.text("recent-activity")
                } else {
                    lang.text("unknown-time")
                })
                .into_any_element(),
        }
    }

    fn undo_toast(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let undo = self.undo.as_ref()?;
        let lang = self.locale;
        Some(
            div()
                .absolute()
                .bottom_4()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("undo-toast")
                        .occlude()
                        .flex()
                        .items_center()
                        .gap_3()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.panel))
                        .px_3()
                        .py_2()
                        .shadow_md()
                        .child(lang.text(if undo.task.status == TaskMarker::Done {
                            "task-completed"
                        } else {
                            "task-updated"
                        }))
                        .child(
                            button("undo", lang.text("undo"), p)
                                .track_focus(&undo.focus)
                                .debug_selector(|| "undo-status".into())
                                .on_click(cx.listener(
                                    |app, event: &gpui::ClickEvent, window, cx| {
                                        app.undo_status(cx);
                                        if event.is_keyboard() && app.undo.is_none() {
                                            app.focus.focus(window, cx);
                                        }
                                    },
                                )),
                        ),
                ),
        )
    }

    fn theme_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.locale;
        div().absolute().top_3().right_8().child(
            Button::new("toolbar-theme")
                .small()
                .ghost()
                .icon(Icon::empty().path(if self.dark {
                    "icons/sun.svg"
                } else {
                    "icons/moon.svg"
                }))
                .tooltip(lang.text(if self.dark {
                    "theme-light"
                } else {
                    "theme-dark"
                }))
                .on_click(cx.listener(|app, _, window, cx| app.toggle_theme(window, cx))),
        )
    }

    fn titlebar_drag_region(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("titlebar-drag-region")
            .absolute()
            .top_0()
            .left(Tokens::ROW_PRIORITY_GUTTER)
            .right_0()
            .h(Tokens::TITLEBAR_HEIGHT)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.titlebar_pressed = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.titlebar_pressed = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.titlebar_pressed = false),
            )
            .on_mouse_move(cx.listener(|app, event: &gpui::MouseMoveEvent, window, _| {
                if std::mem::take(&mut app.titlebar_pressed)
                    && event.pressed_button == Some(MouseButton::Left)
                {
                    window.start_window_move();
                }
            }))
            .on_double_click(|_, window, _| window.titlebar_double_click())
    }
    fn task_list(&mut self, p: Palette, cx: &Context<Self>) -> Div {
        let (entries, total, completed_count, hierarchy) = self.prepare_entries();
        let cards = card_slots(&entries);
        let this: WeakEntity<Self> = cx.weak_entity();
        let body = list(self.list.clone(), move |i, _, cx| {
            this.update(cx, |app, cx| {
                let row: AnyElement = if i == 0 {
                    app.heading_notices(total, completed_count, p, cx)
                        .into_any_element()
                } else {
                    let entry = entries[i - 1];
                    let layout = entry
                        .task_index()
                        .and_then(|index| hierarchy.get(&index))
                        .copied()
                        .unwrap_or_default();
                    app.entry_row(entry, layout, p, cx)
                };
                // Each page group is one card: the header closes the top with rounded corners,
                // every task row carries the sides, and the last row closes the bottom.
                let slot = i
                    .checked_sub(1)
                    .and_then(|index| cards.get(index))
                    .copied()
                    .unwrap_or_default();
                let gap = i
                    .checked_sub(1)
                    .and_then(|index| entries.get(index))
                    .is_some_and(|entry| matches!(entry, Entry::Section { gap: true, .. }));
                let card = div()
                    .when(slot.header, |el| {
                        el.border_1()
                            .border_b_0()
                            .border_color(rgb(p.line))
                            .rounded_t(Tokens::RADIUS_XL)
                    })
                    .when(slot.row, |el| {
                        el.border_l_1().border_r_1().border_color(rgb(p.line))
                    })
                    .when(slot.last, |el| {
                        el.border_b_1()
                            .border_color(rgb(p.line))
                            .rounded_b(Tokens::RADIUS_XL)
                    })
                    .when(slot.header || slot.row, |el| el.overflow_hidden());
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(Tokens::LIST_COLUMN_WIDTH)
                            .px_6()
                            .when(gap, |el| el.pt(Tokens::SPACE_10))
                            .child(card.child(row)),
                    )
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("task-list-heading")
                    .debug_selector(|| "task-list-heading".into())
                    .flex()
                    .justify_center()
                    .flex_shrink_0()
                    .bg(rgb(p.canvas))
                    .occlude()
                    .child(
                        div()
                            .w_full()
                            .max_w(Tokens::LIST_COLUMN_WIDTH)
                            .px_6()
                            .pb_3()
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(self.heading(total, p, cx))
                            .children(self.update_notice(p, cx)),
                    ),
            )
            .child(
                div()
                    .id("task-list-viewport")
                    .debug_selector(|| "task-list-viewport".into())
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body.size_full()),
            )
    }
}

impl Render for TodoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_editor(window, cx);
        let p = Palette::new(self.dark);
        let content = if let Some(editor) = &self.editor {
            self.details(editor, p, cx)
        } else if self.view == View::Calendar {
            self.entries.clear();
            self.calendar(p, cx).into_any_element()
        } else {
            self.task_list(p, cx).into_any_element()
        };
        div()
            .id("logseq-todo")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::search_key_down))
            .capture_key_down(cx.listener(Self::editor_key_down))
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            // The system UI font covers Latin; without a CJK fallback the platform picks a serif
            // face for Chinese, which reads as a different app.
            .font(Font {
                fallbacks: Some(FontFallbacks::from_fonts(vec![
                    "PingFang SC".to_owned(),
                    "Hiragino Sans GB".to_owned(),
                    "Microsoft YaHei".to_owned(),
                    "Noto Sans CJK SC".to_owned(),
                ])),
                ..Default::default()
            })
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .text_sm()
            .when(MACOS_TITLEBAR, |el| {
                el.child(
                    div()
                        .relative()
                        .h(Tokens::TITLEBAR_HEIGHT)
                        .flex_shrink_0()
                        .child(Self::sidebar_frame(p).h_full())
                        .when(!window.is_fullscreen(), |el| {
                            el.child(Self::titlebar_drag_region(cx))
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(p, cx))
                    .child(
                        div()
                            .relative()
                            .min_w_0()
                            .h_full()
                            .flex_1()
                            .child(content)
                            .when_some(self.undo_toast(p, cx), |el, toast| {
                                el.child(deferred(toast).with_priority(2))
                            })
                            .when(self.editor.is_none(), |el| el.child(self.theme_toolbar(cx))),
                    ),
            )
    }
}

/// Which part of a page card an entry draws: the rounded header, a side-bordered row, or the
/// closing row that rounds the bottom.
#[derive(Clone, Copy, Default)]
struct CardSlot {
    header: bool,
    row: bool,
    last: bool,
}

/// One card per section header and the task rows that follow it; everything else (completed,
/// activity) keeps its own spacing and stays outside the cards.
fn card_slots(entries: &[Entry]) -> Vec<CardSlot> {
    let mut slots = vec![CardSlot::default(); entries.len()];
    let mut i = 0;
    while i < entries.len() {
        if matches!(entries[i], Entry::Section { .. }) {
            slots[i].header = true;
            let mut j = i + 1;
            while j < entries.len() && matches!(entries[j], Entry::Task { .. }) {
                slots[j].row = true;
                j += 1;
            }
            slots[if j > i + 1 { j - 1 } else { i }].last = true;
            i = j;
        } else {
            i += 1;
        }
    }
    slots
}
