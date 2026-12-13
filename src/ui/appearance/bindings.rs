use std::{collections::BTreeSet, sync::Arc};

use gpui::{AnyElement, Context, Div, SharedString, div, prelude::*, px};
use logseq_todo::{
    presentation::{TaskHierarchy, calendar_buckets, task_hierarchy, task_lookup},
    tasks::{Task, TaskId, View},
};

use super::super::components::task::{
    ChildPreview, OutlineRow, PreviewLine, PreviewTask, RowMotion, TaskDetails, TaskDetailsEvent,
    TaskRow, TaskRowEvent,
};
use super::super::events::EventHandler;
use super::super::view_actions::EditRepeat;
use super::super::{Editor, TodoApp};
use super::{list::PreviewGroup, page_label};
use crate::locale::Locale;
use crate::ui::components::calendar::{Calendar, CalendarEntry, CalendarEvent};
use crate::ui::components::navigation::{NavEntry, SearchBar, Shortcut, Sidebar, SidebarEvent};
use crate::ui::components::task::TaskAction;
use crate::ui::theme::Palette;
use crate::ui::view_actions::ViewAction;

impl TodoApp {
    pub(super) fn task_row(
        &self,
        index: usize,
        hierarchy: TaskHierarchy,
        preview: Option<&PreviewGroup>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let task = &self.tasks[index];
        let preview = preview.map(|group| self.child_preview(group, 0, p, cx));
        let motion = self
            .motion
            .as_ref()
            .filter(|motion| motion.before.same_position(task));
        let view_task = motion.map_or(task, |motion| &motion.before);
        TaskRow {
            index,
            task: task.clone(),
            motion: motion.map(|motion| RowMotion {
                before: motion.before.status,
                collapsing: motion.collapsing,
                height: motion.height,
            }),
            editable: self.rows_editable(),
            selected: self.selected.as_ref() == Some(task.id()),
            compact: self.compact,
            depth: hierarchy.depth,
            progress: hierarchy.progress,
            expanded: (hierarchy.children > 0 || preview.is_some())
                .then(|| self.list_expanded(task.id(), hierarchy.depth)),
            preview,
            locale: self.locale,
            today: self.today,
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

    fn rows_editable(&self) -> bool {
        !self.busy() && !self.motion.as_ref().is_some_and(|motion| motion.leaving)
    }

    pub(super) fn child_preview(
        &self,
        group: &PreviewGroup,
        base_depth: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> ChildPreview {
        let editable = self.rows_editable();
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
                        enabled: editable,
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
        })
    }

    pub(super) fn details(
        &self,
        editor: &Editor,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(index) = self.task_index(&editor.task) else {
            return div().id("task-details-missing").into_any_element();
        };
        let task = &self.tasks[index];
        let id = task.id().clone();
        TaskDetails {
            task: task.clone(),
            page: page_label(task, self.locale),
            view: self.locale.view(self.view),
            outline: outline_rows(task, &self.tasks),
            progress: task_hierarchy(&self.tasks, &[index])[&index].progress,
            input: editor.input.clone(),
            dates: editor.dates.clone(),
            repeat: editor.repeat,
            locale: self.locale,
            today: self.today,
            busy: self.busy(),
            error: self.error.clone(),
            palette: p,
            on_event: self.view_actions(cx).map(move |event| match event {
                TaskDetailsEvent::Edit(change) => ViewAction::EditTask(id.clone(), change),
                TaskDetailsEvent::Close => ViewAction::CloseDetails,
                TaskDetailsEvent::OpenSource => ViewAction::OpenSource(id.clone()),
                TaskDetailsEvent::Select(task) => ViewAction::SelectTask(task),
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
            }),
        }
        .into_any_element()
    }

    pub(super) fn search_bar(&self, p: Palette) -> SearchBar {
        SearchBar {
            input: self.filters.input.clone(),
            palette: p,
            scope: self
                .filters
                .is_active()
                .then(|| SharedString::from(self.locale.view(self.view))),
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
            views: View::PLANNING
                .into_iter()
                .map(count)
                .chain([NavEntry {
                    view: View::Calendar,
                    count: None,
                }])
                .collect(),
            cards: self
                .config
                .cards_enabled
                .then(|| self.cards_sidebar_item(p, cx).into_any_element()),
            statuses: self
                .status_views()
                .into_iter()
                .map(|(view, count)| NavEntry {
                    view,
                    count: Some(count),
                })
                .collect(),
            shortcuts: shortcuts(self.locale),
            show_shortcuts: self.show_shortcuts,
            settings: self.settings(cx).into_any_element(),
            on_event: self.view_actions(cx).map(|event| match event {
                SidebarEvent::ChooseGraph => ViewAction::ChooseGraph,
                SidebarEvent::Navigate(view) => ViewAction::Navigate(view),
                SidebarEvent::ToggleShortcuts => ViewAction::ToggleShortcuts,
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
                filter: has_graph.then(|| self.search_bar(p).into_any_element()),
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
        .rev()
        .map(|entry| (entry, 0))
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    while let Some((entry, offset)) = pending.pop() {
        let task = entry.task().and_then(|id| tasks.get(id)).copied();
        let level = offset + entry.bullet().level();
        rows.push(OutlineRow {
            text: entry.bullet().text().to_owned(),
            level,
            task: task.cloned(),
            fold: entry.fold().clone(),
            expanded: None,
        });
        if let Some(task) = task {
            pending.extend(task.outline().iter().rev().map(|entry| (entry, level)));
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
    [
        ("j / k", lang.text("shortcut-move")),
        ("x", lang.text("shortcut-complete")),
        ("w", lang.text("shortcut-work")),
        ("e", lang.text("shortcut-edit")),
        ("o", lang.text("open-in-logseq")),
        ("1–0", lang.text("shortcut-view")),
        ("c", lang.view(View::Calendar)),
        ("/", lang.text("shortcut-search")),
        ("Esc", lang.text("shortcut-clear-search")),
        ("d", lang.text("settings-density")),
    ]
    .into_iter()
    .map(|(keys, label)| Shortcut { keys, label })
    .collect()
}
