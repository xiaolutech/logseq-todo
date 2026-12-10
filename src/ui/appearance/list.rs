use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Div, Font, FontFallbacks, MouseButton, Render, WeakEntity, Window,
    deferred, div, list, prelude::*, px, rgb,
};
use gpui_component::{InteractiveElementExt as _, calendar::Date};
use logseq_graph::domain::{PlanningKind, TaskMarker};
use logseq_todo::{
    presentation::{PreviewLine, TaskHierarchy, nest_task_groups, row_previews, task_hierarchy},
    tasks::{Task, View},
};

use super::super::day::to_civil;
use super::super::{Group, Surface, TodoApp};
use super::{Entry, MACOS_TITLEBAR};
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::button;

impl TodoApp {
    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self
            .editor
            .as_ref()
            .and_then(|editor| self.task_index(&editor.task));
        if let Some(sync) = self.sync_title.take()
            && let Some((editor, index)) = self.editor.as_ref().zip(index)
            && editor.task == sync.task
            && editor.input.read(cx).value().as_ref() == sync.field
            && self.tasks[index].editable_text() == sync.persisted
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

    fn prepare_entries(&mut self) -> ListRows {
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
            // Completed work is a section like any other, not a disclosure at the end of the
            // list: it keeps its own card header and always shows its rows.
            entries.push(Entry::Completed(completed_count));
            total += completed_count;
            let completed_hierarchy = task_hierarchy(&self.tasks, &completed);
            let groups = nest_task_groups(&self.tasks, vec![((), completed)], &completed_hierarchy);
            hierarchy.extend(completed_hierarchy);
            entries.extend(
                groups
                    .into_iter()
                    .flat_map(|(_, tasks)| tasks)
                    .filter(|index| self.subtask_visible(*index, &hierarchy))
                    .map(|index| Entry::Task { index }),
            );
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
        // Every row previews its own outline, minus the subtrees that have rows here.
        let rows = entries
            .iter()
            .filter_map(|entry| entry.task_index())
            .collect::<Vec<_>>();
        let previews = interleaved_previews(&self.tasks, &rows, &hierarchy, self.compact);
        self.entries.clone_from(&entries);
        ListRows {
            entries,
            total,
            completed: completed_count,
            hierarchy,
            previews,
        }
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
        previews: &[PreviewGroup],
        hierarchy_by_index: &HashMap<usize, TaskHierarchy>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.locale;
        match entry {
            Entry::Section {
                section,
                first,
                count,
                ..
            } => div()
                .child(self.section_header(section, &self.tasks[first], count, p))
                .into_any_element(),
            Entry::Task { index } => {
                let primary = previews.first().filter(|group| group.owner == index);
                let row = self.task_row(index, hierarchy_by_index[&index], primary, p, cx);
                let trailers = &previews[usize::from(primary.is_some())..];
                if trailers.is_empty() {
                    row
                } else {
                    div()
                        .child(row)
                        .children(trailers.iter().map(|group| {
                            self.child_preview(group, hierarchy_by_index[&group.owner].depth, p, cx)
                        }))
                        .into_any_element()
                }
            }
            Entry::Completed(count) => div()
                .child(self.completed_header(count, p))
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
        let rows = self.prepare_entries();
        let cards = card_slots(&rows.entries);
        let this: WeakEntity<Self> = cx.weak_entity();
        let body = list(self.list.clone(), move |i, _, cx| {
            this.update(cx, |app, cx| {
                let row: AnyElement = if i == 0 {
                    app.heading_notices(rows.total, rows.completed, p, cx)
                        .into_any_element()
                } else {
                    let entry = rows.entries[i - 1];
                    let preview = entry
                        .task_index()
                        .and_then(|index| rows.previews.get(&index))
                        .map_or(&[][..], Vec::as_slice);
                    app.entry_row(entry, preview, &rows.hierarchy, p, cx)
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
                    .and_then(|index| rows.entries.get(index))
                    .is_some_and(|entry| {
                        matches!(
                            entry,
                            Entry::Section { gap: true, .. } | Entry::Completed(_)
                        )
                    });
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
                            .child(self.heading(rows.total, p))
                            .children(self.whats_new_notice(p, cx))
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
        #[cfg(any(test, target_os = "macos"))]
        if let Some(surface) = self.pending_surface.take() {
            self.show_surface(surface, window, cx);
        }
        self.sync_editor(window, cx);
        let p = Palette::new(self.dark);
        let content = if let Some(surface) = self.surface {
            match surface {
                Surface::Cards => self.cards_page(p, window, cx).into_any_element(),
                #[cfg(any(test, target_os = "macos"))]
                Surface::About => self.about_page(p, cx).into_any_element(),
                Surface::Settings => self.settings_page(p, cx).into_any_element(),
                Surface::ReleaseNotes => self.release_notes_page(p, cx).into_any_element(),
            }
        } else if let Some(editor) = &self.editor {
            self.details(editor, p, cx)
        } else if self.view == View::Calendar {
            self.entries.clear();
            self.calendar(p, cx).into_any_element()
        } else {
            self.task_list(p, cx).into_any_element()
        };
        let toast = if self.surface.is_some() {
            None
        } else {
            self.undo_toast(p, cx)
        };
        div()
            .id("logseq-todo")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::search_key_down))
            .capture_key_down(cx.listener(Self::editor_key_down))
            .capture_key_down(cx.listener(Self::surface_key_down))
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
                            .when_some(toast, |el, toast| {
                                el.child(deferred(toast).with_priority(2))
                            }),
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

/// Everything one list render needs: the rows themselves, the counts its header reports, each
/// row's place in the hierarchy, and the notes and subtasks it previews under its title.
struct ListRows {
    entries: Vec<Entry>,
    total: usize,
    completed: usize,
    hierarchy: HashMap<usize, TaskHierarchy>,
    previews: HashMap<usize, Vec<PreviewGroup>>,
}

pub(super) struct PreviewGroup {
    pub owner: usize,
    pub start: usize,
    pub lines: Vec<PreviewLine>,
    pub hidden: usize,
}

fn interleaved_previews(
    tasks: &[Task],
    rows: &[usize],
    hierarchy: &HashMap<usize, TaskHierarchy>,
    compact: bool,
) -> HashMap<usize, Vec<PreviewGroup>> {
    let mut previews = row_previews(tasks, rows);
    let mut groups: HashMap<usize, Vec<PreviewGroup>> = HashMap::new();
    let mut subtree_end = vec![rows.len(); rows.len()];
    let mut ancestors: Vec<usize> = Vec::new();
    for (i, index) in rows.iter().enumerate() {
        let depth = hierarchy[index].depth;
        while ancestors.len() > depth {
            subtree_end[ancestors.pop().unwrap()] = i;
        }
        ancestors.push(i);
    }
    for (i, &owner) in rows.iter().enumerate() {
        let Some(mut lines) = previews.remove(&owner) else {
            continue;
        };
        let total = lines.len();
        if compact {
            let mut remaining = 2;
            lines.retain(|line| {
                if line.level != 1 || remaining == 0 {
                    return false;
                }
                remaining -= 1;
                true
            });
        }
        let hidden = total - lines.len();
        let subtree = &rows[i..subtree_end[i]];
        let mut lines = lines.into_iter().enumerate().peekable();
        if lines.peek().is_none() && hidden > 0 {
            groups.entry(owner).or_default().push(PreviewGroup {
                owner,
                start: 0,
                lines: Vec::new(),
                hidden,
            });
        }
        while let Some((start, first)) = lines.next() {
            let next = subtree.partition_point(|&row| tasks[row].block_position() < first.position);
            let anchors = &subtree[next..];
            let mut run = vec![first];
            while lines.peek().is_some_and(|(_, line)| {
                anchors
                    .first()
                    .is_none_or(|&row| line.position < tasks[row].block_position())
            }) {
                run.push(lines.next().unwrap().1);
            }
            groups
                .entry(subtree[next - 1])
                .or_default()
                .push(PreviewGroup {
                    owner,
                    start,
                    lines: run,
                    hidden: if lines.peek().is_none() { hidden } else { 0 },
                });
        }
    }
    for (&row, groups) in &mut groups {
        groups.sort_by_key(|group| {
            (
                group.owner != row,
                group.lines.first().map(|line| line.position),
            )
        });
    }
    groups
}

/// One card per section header and the task rows that follow it; everything else (completed,
/// activity) keeps its own spacing and stays outside the cards.
fn card_slots(entries: &[Entry]) -> Vec<CardSlot> {
    let mut slots = vec![CardSlot::default(); entries.len()];
    let mut i = 0;
    while i < entries.len() {
        if matches!(entries[i], Entry::Section { .. } | Entry::Completed(_)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A completed section is a section: it opens a card, its rows sit inside it, and the card
    /// closes on the last row — the same shape as any other group.
    #[test]
    fn a_completed_section_wraps_its_rows_in_one_card() {
        let entries = vec![
            Entry::Section {
                section: Group::Working,
                first: 0,
                count: 1,
                gap: false,
            },
            Entry::Task { index: 0 },
            Entry::Completed(2),
            Entry::Task { index: 1 },
            Entry::Task { index: 2 },
        ];
        let slots = card_slots(&entries);
        assert!(slots[0].header && !slots[0].row && !slots[0].last);
        assert!(
            !slots[1].header && slots[1].row && slots[1].last,
            "a one-row section closes on that row"
        );
        assert!(slots[2].header, "completed opens its own card");
        assert!(slots[3].row && !slots[3].last);
        assert!(
            slots[4].row && slots[4].last,
            "the completed card closes on its last row"
        );
    }
}
