use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Div, Font, FontFallbacks, MouseButton, Orientation, Render, Role,
    WeakEntity, Window, deferred, div, list, prelude::*, px, rgb,
};
#[cfg(test)]
use gpui_base::TestSupportExt as _;
use gpui_component::{InteractiveElementExt as _, tooltip::Tooltip};
use logseq_graph::domain::TaskMarker;
use logseq_todo::{
    presentation::{PreviewLine, TaskHierarchy, nest_task_groups, row_previews, task_hierarchy},
    tasks::{Task, View},
};

use super::super::outliner::{BlockKey, DeleteBlock, IndentBlock, NewBlock, OutdentBlock};
use super::super::{Group, Surface, TodoApp};
use super::{Entry, MACOS_TITLEBAR};
use crate::ui::theme::{Palette, Tokens};
use crate::ui::widgets::button;

impl TodoApp {
    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_after_save.take()
            && self.editor.is_none()
            && !self.busy()
            && let Some(index) = self.task_index(&id)
        {
            if self.held_draft_of(&id).is_some() {
                // A pending open for the task a recovered draft belongs to: the retry path
                // reopens it with the draft text instead of refusing like a row click does.
                self.reopen_draft_task(window, cx);
            } else {
                self.show_editor(index, window, cx);
            }
        }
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
            // list: it keeps its own header and always shows its rows.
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
        narrow: bool,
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
                let row = self.task_row(index, hierarchy_by_index[&index], primary, narrow, p, cx);
                let trailers = &previews[usize::from(primary.is_some())..];
                if trailers.is_empty() {
                    row
                } else {
                    div()
                        .child(row)
                        .children(trailers.iter().map(|group| {
                            self.child_preview(
                                group,
                                hierarchy_by_index[&group.owner].depth,
                                narrow,
                                p,
                                cx,
                            )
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
            .left(Tokens::TITLEBAR_LEFT_INSET)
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
    fn task_list(&mut self, p: Palette, window: &Window, cx: &Context<Self>) -> Div {
        let rows = self.prepare_entries();
        let narrow = self.list_narrow(window);
        let this: WeakEntity<Self> = cx.weak_entity();
        let body = list(self.list.clone(), move |i, _, cx| {
            this.update(cx, |app, cx| {
                let entry = i.checked_sub(1).map(|index| rows.entries[index]);
                let row: AnyElement = if let Some(entry) = entry {
                    let preview = entry
                        .task_index()
                        .and_then(|index| rows.previews.get(&index))
                        .map_or(&[][..], Vec::as_slice);
                    app.entry_row(entry, preview, &rows.hierarchy, narrow, p, cx)
                } else {
                    app.heading_notices(rows.total, rows.completed, p, cx)
                        .into_any_element()
                };
                let gap = matches!(
                    entry,
                    Some(Entry::Section { gap: true, .. } | Entry::Completed(_))
                );
                let grouped = matches!(entry, Some(Entry::Section { .. } | Entry::Completed(_)))
                    || (matches!(entry, Some(Entry::Task { .. })) && !app.terminal_view());
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(Tokens::LIST_COLUMN_WIDTH)
                            .px_6()
                            .when(gap, |el| el.pt(px(16.)))
                            .child(div().when(grouped, |el| el.px(px(1.))).child(row)),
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
                            .child(self.heading(rows.total, p, cx))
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
        if let Some(path) = self.open_graph_after_save.take() {
            self.open(path, window, cx);
        }
        self.sync_editor(window, cx);
        let p = Palette::new(self.dark);
        let content = if let Some(surface) = self.surface {
            match surface {
                Surface::Cards => self.cards_page(p, window, cx).into_any_element(),
                #[cfg(any(test, target_os = "macos"))]
                Surface::About => self.about_page(p, cx).into_any_element(),
                Surface::Settings => self.settings_page(p, window, cx).into_any_element(),
                Surface::ReleaseNotes => self.release_notes_page(p, cx).into_any_element(),
            }
        } else if self.editor.is_some() {
            if self.zoom_in_pane(window) {
                let pane = self.zoom_pane_width(window);
                let (min, max) = TodoApp::zoom_pane_width_limits(window);
                let resizing = self.pane_resizing || self.pane_separator_focus.is_focused(window);
                let hint = self.locale.text("resize-pane-hint");
                let separator = div()
                    .id("zoom-pane-separator")
                    .debug_selector(|| "zoom-pane-separator".into())
                    .track_focus(&self.pane_separator_focus)
                    .tab_index(0)
                    .tab_stop(true)
                    .role(Role::Splitter)
                    .aria_label(self.locale.text("resize-pane"))
                    .aria_description(hint.clone())
                    .aria_keyshortcuts("Left Right")
                    .aria_orientation(Orientation::Vertical)
                    .aria_numeric_value(pane.as_f32() as f64)
                    .aria_min_numeric_value(min.as_f32() as f64)
                    .aria_max_numeric_value(max.as_f32() as f64)
                    .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                    .cursor_col_resize()
                    .absolute()
                    .top_0()
                    .left(px(-2.5))
                    .w(px(5.))
                    .h_full()
                    .flex()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _: &gpui::MouseDownEvent, window, cx| {
                            app.start_pane_resize(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_double_click(cx.listener(|app, _: &gpui::ClickEvent, _, cx| {
                        app.reset_zoom_pane_width(cx);
                    }))
                    .child(div().w(px(1.)).h_full().bg(rgb(if resizing {
                        p.blue
                    } else {
                        p.line
                    })));
                #[cfg(test)]
                let separator = separator.test_support();
                let focus_ring = self.pane_focus.is_focused(window).then(|| {
                    div()
                        .debug_selector(|| "zoom-pane-focus-ring".into())
                        .absolute()
                        .inset(px(2.))
                        .border_2()
                        .border_color(rgb(p.blue))
                });
                div()
                    .size_full()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.task_list(p, window, cx)),
                    )
                    .child(
                        div()
                            .relative()
                            .w(px(0.))
                            .h_full()
                            .flex_shrink_0()
                            .child(separator),
                    )
                    .child(
                        div()
                            .id("zoom-pane")
                            .debug_selector(|| "zoom-pane".into())
                            .track_focus(&self.pane_focus)
                            .tab_index(0)
                            .tab_stop(true)
                            .aria_label(self.locale.text("task-details"))
                            .w(pane)
                            .h_full()
                            .flex_shrink_0()
                            .when_some(focus_ring, |el, ring| el.child(ring))
                            .child(self.details(true, true, p, cx)),
                    )
                    .into_any_element()
            } else {
                self.details(false, self.pane_available(window), p, cx)
            }
        } else if self.view == View::Calendar {
            self.entries.clear();
            self.calendar(p, cx).into_any_element()
        } else {
            self.task_list(p, window, cx).into_any_element()
        };
        let toast = if self.surface.is_some() {
            None
        } else {
            self.undo_toast(p, cx)
        };
        // The held draft floats over the window's content, on every page: it belongs to the
        // window, not to a page, and its buttons can be reached without focusing a Zoom's title.
        let draft_notice = self.draft_notice(p, cx);
        div()
            .id("logseq-todo")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::search_key_down))
            .capture_key_down(cx.listener(Self::editor_key_down))
            .on_action(cx.listener(|app, _: &NewBlock, window, cx| {
                app.block_action(BlockKey::Enter, window, cx)
            }))
            .on_action(cx.listener(|app, _: &IndentBlock, window, cx| {
                app.block_action(BlockKey::Indent, window, cx)
            }))
            .on_action(cx.listener(|app, _: &OutdentBlock, window, cx| {
                app.block_action(BlockKey::Outdent, window, cx)
            }))
            .on_action(cx.listener(|app, _: &DeleteBlock, window, cx| {
                app.block_action(BlockKey::Backspace, window, cx)
            }))
            .capture_key_down(cx.listener(Self::surface_key_down))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(
                cx.listener(|app, event: &gpui::MouseMoveEvent, window, cx| {
                    app.pane_mouse_move(event, window, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _: &gpui::MouseUpEvent, window, cx| {
                    app.pane_mouse_up(window, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _: &gpui::MouseUpEvent, window, cx| {
                    app.pane_mouse_up(window, cx)
                }),
            )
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
                            })
                            .when_some(draft_notice, |el, notice| {
                                el.child(deferred(notice).with_priority(2))
                            }),
                    ),
            )
    }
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
