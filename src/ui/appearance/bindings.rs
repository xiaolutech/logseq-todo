use std::{collections::BTreeSet, sync::Arc};

use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px};
use logseq_todo::{
    presentation::{TaskHierarchy, calendar_buckets, task_hierarchy, task_lookup},
    tasks::{Task, TaskId, View},
};

use super::super::TodoApp;
use super::super::components::task::{
    ChildPreview, Crumb, OutlineRow, PreviewLine, PreviewTask, RowMotion, RowPickerOpen,
    TaskDetails, TaskDetailsEvent, TaskRow, TaskRowEvent,
};
use super::super::events::EventHandler;
use super::super::outliner::BlockDraft;
use super::super::view_actions::EditRepeat;
use super::{list::PreviewGroup, page_label};
use crate::locale::Locale;
use crate::ui::components::calendar::{Calendar, CalendarEntry, CalendarEvent};
use crate::ui::components::navigation::{NavEntry, SearchBar, Shortcut, Sidebar, SidebarEvent};
use crate::ui::components::task::TaskAction;
use crate::ui::theme::Palette;
use crate::ui::view_actions::ViewAction;
use crate::ui::workflow::StatusOptions;

impl TodoApp {
    fn status_options(&self) -> StatusOptions {
        StatusOptions {
            workflow: self.workflow,
            show_waiting: self.config.show_waiting,
        }
    }

    pub(super) fn task_row(
        &self,
        index: usize,
        hierarchy: TaskHierarchy,
        preview: Option<&PreviewGroup>,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = &self.tasks[index];
        let preview = preview.map(|group| self.child_preview(group, 0, narrow, p, cx));
        let motion = self.row_motion(task);
        let view_task = motion.map_or(task, |motion| &motion.before);
        TaskRow {
            index,
            task: task.clone(),
            motion: motion.map(|motion| RowMotion {
                before: motion.before.status,
                collapsing: motion.collapsing,
                height: motion.height,
            }),
            editable: self.row_editable(task),
            status_options: self.status_options(),
            selected: self.selected.as_ref() == Some(task.id()),
            picker: self
                .row_picker
                .as_ref()
                .filter(|(id, _)| id == task.id())
                .map(|(_, picker)| *picker),
            compact: self.compact,
            narrow,
            depth: hierarchy.depth,
            progress: hierarchy.progress,
            expanded: (hierarchy.children > 0 || preview.is_some())
                .then(|| self.list_expanded(task.id(), hierarchy.depth)),
            preview,
            locale: self.locale,
            today: self.today,
            due_soon_days: self.horizon().due_soon(),
            view: self.view,
            view_date: (self.view != View::Today || view_task.is_active())
                .then(|| {
                    self.view
                        .matching_date(view_task, self.today, self.horizon())
                })
                .flatten(),
            activity_time: self
                .terminal_view()
                .then(|| self.activity.time(task))
                .flatten(),
            palette: p,
            on_event: self.task_row_events(task.id().clone(), cx),
        }
        .into_any_element()
    }

    pub(in crate::ui) fn row_editable(&self, task: &Task) -> bool {
        !self.busy() && !self.row_leaving(task)
    }

    pub(super) fn child_preview(
        &self,
        group: &PreviewGroup,
        base_depth: usize,
        narrow: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> ChildPreview {
        // A nested task previewed here has no row of its own, so it borrows the row's controls: its
        // circle completes it and its title opens it, instead of being text to hunt for elsewhere.
        let lines = group
            .lines
            .iter()
            .map(|line| PreviewLine {
                text: line.text.clone(),
                level: line.level,
                task: line.task.map(|child| {
                    let task = &self.tasks[child];
                    let events = self.task_row_events(task.id().clone(), cx);
                    PreviewTask {
                        status: task.status,
                        priority: task.priority(),
                        enabled: self.row_editable(task),
                        on_complete: events.map(TaskRowEvent::Activate),
                        on_open: events.map(|()| TaskRowEvent::Select),
                    }
                }),
            })
            .collect::<Vec<_>>();
        ChildPreview {
            row: group.owner,
            lines,
            start: group.start,
            hidden: group.hidden,
            base_depth,
            narrow,
            locale: self.locale,
            palette: p,
            on_open: self
                .task_row_events(self.tasks[group.owner].id().clone(), cx)
                .map(|()| TaskRowEvent::Select),
        }
    }

    pub(in crate::ui) fn task_row_events(
        &self,
        id: TaskId,
        cx: &Context<Self>,
    ) -> EventHandler<TaskRowEvent> {
        self.view_actions(cx).map(move |event| match event {
            TaskRowEvent::Select => ViewAction::SelectTask(id.clone()),
            TaskRowEvent::Activate(change) => ViewAction::ActivateTask(id.clone(), change),
            TaskRowEvent::Edit(change) => ViewAction::EditTask(id.clone(), change),
            TaskRowEvent::ExpandSubtasks(expanded) => {
                ViewAction::ExpandListSubtasks(id.clone(), expanded)
            }
            TaskRowEvent::Picker(picker, open) => {
                if open {
                    ViewAction::OpenRowPicker(
                        id.clone(),
                        RowPickerOpen {
                            picker,
                            calendar: false,
                        },
                    )
                } else {
                    ViewAction::CloseRowPicker(id.clone(), picker)
                }
            }
            TaskRowEvent::PickDate(picker) => ViewAction::OpenRowPicker(
                id.clone(),
                RowPickerOpen {
                    picker,
                    calendar: true,
                },
            ),
            TaskRowEvent::Focus => ViewAction::FocusRow(id.clone()),
            TaskRowEvent::OpenInLogseq => ViewAction::OpenInLogseq(id.clone()),
        })
    }

    pub(super) fn details(
        &self,
        pane: bool,
        pane_available: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(editor) = self.editor.as_ref() else {
            return div().id("task-details-missing").into_any_element();
        };
        let Some(index) = self.task_index(&editor.task) else {
            return div().id("task-details-missing").into_any_element();
        };
        let task = &self.tasks[index];
        let id = task.id().clone();
        let lookup = task_lookup(&self.tasks);
        let trail = task
            .ancestors()
            .iter()
            .zip(task.ancestor_tasks())
            .map(|(text, ancestor)| Crumb {
                text: text.clone(),
                task: ancestor
                    .as_ref()
                    .and_then(|ancestor| lookup.get(ancestor))
                    .map(|task| (task.id().clone(), task.status)),
            })
            .collect();
        TaskDetails {
            task: task.clone(),
            status_options: self.status_options(),
            page: page_label(task, self.locale),
            view: self.locale.view(self.view),
            trail,
            pane,
            pane_available,
            outline: outline_rows(task, &self.tasks),
            draft: editor.block.as_ref().map(BlockDraft::view),
            revealed: editor.revealed.clone(),
            progress: task_hierarchy(&self.tasks, &[index])[&index].progress,
            input: editor.input.clone(),
            due_soon_days: self.horizon().due_soon(),
            repeat: editor.repeat,
            locale: self.locale,
            today: self.today,
            busy: self.busy(),
            error: self.error.clone(),
            palette: p,
            on_event: self.view_actions(cx).map(move |event| match event {
                TaskDetailsEvent::Edit(change) => ViewAction::EditTask(id.clone(), change),
                TaskDetailsEvent::Close => ViewAction::CloseDetails,
                TaskDetailsEvent::Select(task) => ViewAction::ZoomInto(task),
                TaskDetailsEvent::EditBlock(owner, target) => ViewAction::EditBlock(owner, target),
                TaskDetailsEvent::Reveal(field) => ViewAction::RevealField(field),
                TaskDetailsEvent::SetDate(kind, day) => ViewAction::SetDate(kind, day),
                TaskDetailsEvent::EditSubtask(task, action) => ViewAction::EditTask(task, action),
                TaskDetailsEvent::FoldBlock(block, collapsed) => {
                    ViewAction::FoldBlock(id.clone(), block, collapsed)
                }
                TaskDetailsEvent::EditRepeat => {
                    ViewAction::EditRepeat(id.clone(), EditRepeat::Open)
                }
                TaskDetailsEvent::RepeatEditor(action) => {
                    ViewAction::RepeatEditor(id.clone(), action)
                }
                TaskDetailsEvent::OpenFullPage => ViewAction::OpenFullPage,
                TaskDetailsEvent::OpenInPane => ViewAction::OpenInPane,
            }),
        }
        .into_any_element()
    }

    pub(super) fn search_bar(&self, p: Palette, cx: &Context<Self>) -> SearchBar {
        let active = self.filters.is_active();
        SearchBar {
            input: self.filters.input.clone(),
            palette: p,
            scope: active.then(|| SharedString::from(self.locale.view(self.view))),
            clear: active.then(|| {
                (
                    SharedString::from(self.locale.text("shortcut-clear-search")),
                    self.view_actions(cx).map(|()| ViewAction::ClearSearch),
                )
            }),
        }
    }

    pub(super) fn sidebar_frame(p: Palette) -> Div {
        Sidebar::frame(p)
    }

    pub(super) fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> Sidebar {
        let count = |view| NavEntry {
            view,
            count: Some(self.view_count(view)),
        };
        Sidebar {
            locale: self.locale,
            palette: p,
            selected: self.surface.is_none().then_some(self.view),
            graph: self.opening.as_ref().or(self.root.as_ref()).cloned(),
            views: View::PLAN_ROWS
                .into_iter()
                .flat_map(|view| {
                    [
                        Some(view),
                        (view == View::Today && self.config.show_waiting).then_some(View::Waiting),
                    ]
                    .into_iter()
                    .flatten()
                })
                .map(count)
                .collect(),
            overdue: self.view_count(View::Overdue),
            cards: self
                .config
                .cards_enabled
                .then(|| self.cards_footer_button(p, cx).into_any_element()),
            shortcuts: shortcuts(self.locale),
            settings: self.settings(cx).into_any_element(),
            on_event: self.view_actions(cx).map(|event| match event {
                SidebarEvent::ChooseGraph => ViewAction::ChooseGraph,
                SidebarEvent::Navigate(view) => ViewAction::Navigate(view),
            }),
        }
    }

    pub(super) fn calendar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let has_graph = self.root.is_some() || self.opening.is_some();
        let visible_days: BTreeSet<_> = self
            .calendar_mode
            .weeks(self.calendar_anchor)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        let days = calendar_buckets(
            self.tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| self.filters.matches(task)),
        )
        .into_iter()
        .filter(|(day, _)| visible_days.contains(day))
        .map(|(day, entries)| {
            (
                day,
                entries
                    .into_iter()
                    .map(|(index, kind)| {
                        let task = &self.tasks[index];
                        CalendarEntry {
                            index,
                            id: task.id().clone(),
                            title: task.title.clone().into(),
                            untitled: task.title_text().is_empty(),
                            status: task.status,
                            kind,
                        }
                    })
                    .collect(),
            )
        })
        .collect();
        let mut notices = Vec::new();
        if let Some(notice) = self.whats_new_notice(p, cx) {
            notices.push(notice.into_any_element());
        }
        if let Some(notice) = self.update_notice(p, cx) {
            notices.push(notice.into_any_element());
        }
        notices.push(self.heading_notices(0, 0, p, cx).into_any_element());
        let events = self.view_actions(cx).map(|event| match event {
            CalendarEvent::ShowDate(date) => ViewAction::CalendarDate(date),
            CalendarEvent::SetMode(mode) => ViewAction::CalendarMode(mode),
            CalendarEvent::OpenDay(day) => ViewAction::OpenDay(day),
            CalendarEvent::CloseDay(day) => ViewAction::CloseDay(day),
            CalendarEvent::SelectTask(id) => ViewAction::SelectTask(id),
            CalendarEvent::CompleteTask(id) => ViewAction::ActivateTask(id, TaskAction::Complete),
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .px_6()
            .pt(px(20.))
            .pb_6()
            .child(Calendar {
                locale: self.locale,
                today: self.today,
                anchor: self.calendar_anchor,
                mode: self.calendar_mode,
                open_day: self.calendar_popup,
                selected: self.editor.as_ref().map(|editor| editor.task.clone()),
                completable: !self.busy(),
                days: has_graph.then(|| Arc::new(days)),
                filter: has_graph.then(|| self.search_bar(p, cx).into_any_element()),
                notices,
                palette: p,
                events,
            })
    }
}

fn outline_rows(task: &Task, tasks: &[Task]) -> Vec<OutlineRow> {
    let tasks = task_lookup(tasks);
    let mut pending = task
        .outline()
        .iter()
        .enumerate()
        .rev()
        .map(|(index, entry)| (task.id(), index, entry, 0))
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    while let Some((owner, index, entry, offset)) = pending.pop() {
        let task = entry.task().and_then(|id| tasks.get(id)).copied();
        let level = offset + entry.bullet().level();
        rows.push(OutlineRow {
            text: entry.bullet().text().to_owned(),
            level,
            task: task.cloned(),
            fold: entry.fold().clone(),
            expanded: None,
            owner: owner.clone(),
            entry: index,
        });
        if let Some(task) = task {
            pending.extend(
                task.outline()
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(index, entry)| (task.id(), index, entry, level)),
            );
        }
    }
    for index in 0..rows.len().saturating_sub(1) {
        if rows[index + 1].level > rows[index].level {
            rows[index].expanded = Some(!rows[index].fold.collapsed());
        }
    }
    let mut folded_level = None;
    rows.into_iter()
        .filter(|row| {
            if folded_level.is_some_and(|level| row.level > level) {
                return false;
            }
            folded_level = row.fold.collapsed().then_some(row.level);
            true
        })
        .collect()
}

/// The keys `TodoApp::key_down` binds, in legend order.
fn shortcuts(lang: Locale) -> Vec<Shortcut> {
    let focus_search = if cfg!(target_os = "macos") {
        "⌘F"
    } else {
        "Ctrl+F"
    };
    let toggle_pane = if cfg!(target_os = "macos") {
        "⌘I"
    } else {
        "Ctrl+I"
    };
    [
        ("j/k ↑↓", lang.text("shortcut-move")),
        ("x", lang.text("shortcut-complete")),
        ("w", lang.text("shortcut-work")),
        ("e", lang.text("shortcut-edit")),
        ("o", lang.text("open-in-logseq")),
        ("s", lang.text("shortcut-status")),
        ("p", lang.text("shortcut-priority")),
        ("t", lang.text("shortcut-scheduled")),
        ("u", lang.text("shortcut-deadline")),
        ("1–5", lang.text("shortcut-view")),
        ("c", lang.view(View::Calendar)),
        ("/", lang.text("shortcut-search")),
        (focus_search, lang.text("shortcut-focus-search")),
        (toggle_pane, lang.text("shortcut-toggle-pane")),
        ("F6", lang.text("shortcut-focus-pane")),
        ("Esc", lang.text("shortcut-clear-search")),
        ("d", lang.text("settings-density")),
    ]
    .into_iter()
    .map(|(keys, label)| Shortcut { keys, label })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_legend_lists_the_focus_search_key() {
        let lang = Locale::resolve(None);
        let legend = shortcuts(lang);
        let keys = if cfg!(target_os = "macos") {
            "⌘F"
        } else {
            "Ctrl+F"
        };
        assert!(
            legend.iter().any(|shortcut| shortcut.keys == keys
                && shortcut.label == lang.text("shortcut-focus-search")),
            "{:?}",
            legend
                .iter()
                .map(|shortcut| (shortcut.keys, shortcut.label.clone()))
                .collect::<Vec<_>>()
        );
    }
}
