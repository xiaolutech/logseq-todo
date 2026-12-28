//! Which rows the selected view shows: counts, groups and the completed section.

use std::collections::HashMap;

use chrono::NaiveDate;
use gpui::{Context, Window};
use logseq_graph::domain::TaskMarker;
use logseq_todo::{
    presentation::{CalendarMode, Group, completed_in_view, task_group, terminal_view},
    tasks::{Task, View},
};

use super::{TodoApp, appearance};

impl TodoApp {
    pub(super) fn view_count(&self, view: View) -> usize {
        self.tasks
            .iter()
            .filter(|task| view.includes(task, self.today, self.horizon()))
            .count()
    }

    pub(super) fn switch_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.close_editor(window, cx);
        }
        self.surface = None;
        if view == View::Calendar && self.view != view {
            self.calendar_anchor = self.today;
        }
        if self.view != view {
            self.list_expansion.clear();
        }
        self.view = view;
        self.sync_search_placeholder(window, cx);
        self.calendar_popup = None;
        self.motions.clear();
        self.open_after_save = None;
        self.selected = None;
        self.row_picker = None;
        self.list.reset(0);
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn show_calendar_date(&mut self, date: NaiveDate, cx: &mut Context<Self>) {
        self.calendar_anchor = date;
        self.calendar_popup = None;
        cx.notify();
    }

    pub(super) fn switch_calendar_mode(&mut self, mode: CalendarMode, cx: &mut Context<Self>) {
        if mode != self.calendar_mode {
            self.calendar_mode = mode;
            self.calendar_popup = None;
            cx.notify();
        }
    }

    pub(super) fn groups(&self) -> Vec<(Group, Vec<usize>)> {
        if self.terminal_view() {
            let mut groups = self.activity.groups(
                &self.tasks,
                self.tasks.iter().enumerate().filter_map(|(index, task)| {
                    (self.view.includes(task, self.today, self.horizon())
                        && self.filters.matches(task))
                    .then_some(index)
                }),
            );
            let mut leaving: Vec<(usize, usize, usize)> = self
                .motions
                .iter()
                .filter(|motion| motion.leaving)
                .filter_map(|motion| {
                    let index = self.tasks.iter().position(|task| {
                        motion.before.same_position(task) && self.filters.matches(task)
                    })?;
                    self.entries
                        .split(|entry| matches!(entry, appearance::Entry::Activity { .. }))
                        .skip(1)
                        .enumerate()
                        .find_map(|(group, old_group)| {
                            let position = old_group
                                .iter()
                                .position(|entry| entry.task_index() == Some(index))?;
                            Some((group, position, index))
                        })
                })
                .collect();
            leaving.sort_by_key(|&(group, position, _)| (group, position));
            for (group, position, index) in leaving {
                if let Some(group) = groups.get_mut(group) {
                    if !group.contains(&index) {
                        group.insert(position.min(group.len()), index);
                    }
                } else {
                    groups.push(vec![index]);
                }
            }
            return groups
                .into_iter()
                .map(|tasks| (Group::Activity, tasks))
                .collect();
        }
        let mut positions = HashMap::new();
        let mut groups: Vec<(Group, Vec<usize>)> = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            let before = self
                .row_motion(task)
                .filter(|motion| {
                    self.view
                        .includes(&motion.before, self.today, self.horizon())
                })
                .map(|motion| &motion.before);
            if (before.is_none() && !self.view.includes(task, self.today, self.horizon()))
                || !self.filters.matches(task)
            {
                continue;
            }
            let key = task_group(
                self.view,
                before.unwrap_or(task),
                self.today,
                self.horizon(),
            );
            let page = (key == Group::Page).then(|| task.page());
            let group = positions.entry((key, page)).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[*group].1.push(index);
        }
        if matches!(self.view, View::Today | View::Upcoming | View::Someday) {
            groups.sort_by_key(|(key, _)| *key);
        }
        groups
    }

    pub(super) fn completed_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.tasks.iter().enumerate().filter_map(|(index, task)| {
            (self.completed_in_current_view(task)
                && !self.row_leaving(task)
                && self.filters.matches(task))
            .then_some(index)
        })
    }

    fn completed_in_current_view(&self, task: &Task) -> bool {
        // A view that lists no finished work shows none, whatever this session remembers: that
        // memory exists so a row keeps its place while it is being finished and undone.
        task.status == TaskMarker::Done
            && self.view.lists_completed()
            && (completed_in_view(
                self.view,
                task,
                self.today,
                self.activity.time(task),
                self.horizon(),
            ) || self
                .completed
                .iter()
                .any(|(view, before)| *view == self.view && before.same_position(task)))
    }

    pub(super) fn terminal_view(&self) -> bool {
        terminal_view(self.view)
    }

    /// Whether the current view and filter give this task a row, including a row still animating
    /// out after an edit moved it out of the view.
    pub(super) fn task_in_view(&self, task: &Task) -> bool {
        if self.view == View::Calendar || !self.filters.matches(task) {
            return false;
        }
        if self.view.includes(task, self.today, self.horizon())
            || self.completed_in_current_view(task)
        {
            return true;
        }
        self.motions.iter().any(|motion| {
            motion.before.same_position(task)
                && self
                    .view
                    .includes(&motion.before, self.today, self.horizon())
                && self.filters.matches(&motion.before)
        })
    }
}
