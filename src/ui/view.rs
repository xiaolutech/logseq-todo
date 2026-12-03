//! Which rows the selected view shows: counts, groups and the completed section.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use gpui::{Context, ListOffset, Window, px};
use logseq_graph::domain::TaskMarker;
use logseq_todo::{
    presentation::{
        CalendarMode, Group, calendar_shows, completed_in_view, populated_statuses, task_group,
        terminal_view,
    },
    tasks::{Tag, Task, View},
};

use super::{TodoApp, appearance};

impl TodoApp {
    pub(super) fn view_count(&self, view: View) -> usize {
        self.tasks
            .iter()
            .filter(|task| view.includes(task, self.today))
            .count()
    }

    pub(super) fn status_views(&self) -> Vec<(View, usize)> {
        populated_statuses(|view| self.view_count(view))
    }

    pub(super) fn view_tags(&self) -> Vec<Tag> {
        let calendar_range = if self.view == View::Calendar {
            let mut dates = self
                .calendar_mode
                .weeks(self.calendar_anchor)
                .into_iter()
                .flatten()
                .flatten();
            dates
                .next()
                .zip(dates.next_back())
                .map(|(first, last)| first..=last)
        } else {
            None
        };
        self.tasks
            .iter()
            .filter(|task| {
                if let Some(range) = &calendar_range {
                    calendar_shows(task)
                        && task.calendar_dates().any(|(date, _)| range.contains(&date))
                } else {
                    self.view.includes(task, self.today) || self.completed_in_current_view(task)
                }
            })
            .flat_map(Task::tags)
            .map(|tag| (tag.key.as_str(), tag))
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .cloned()
            .collect()
    }

    pub(super) fn switch_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.close_editor(window, cx);
        }
        if view == View::Calendar && self.view != view {
            self.calendar_anchor = self.today;
        }
        if self.view != view {
            self.list_expansion.clear();
        }
        self.view = view;
        self.calendar_popup = None;
        self.motion = None;
        self.show_completed = false;
        self.selected = None;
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

    pub(super) fn toggle_completed(&mut self, cx: &mut Context<Self>) {
        let anchor = self
            .entries
            .iter()
            .position(|entry| matches!(entry, appearance::Entry::Completed(_)))
            .map(|index| index + 1);
        self.show_completed = !self.show_completed;
        self.list.reset(0);
        if let Some(item_ix) = anchor {
            self.external_anchor = Some((
                ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                },
                None,
            ));
        }
        cx.notify();
    }

    pub(super) fn groups(&self) -> Vec<(Group, Vec<usize>)> {
        if self.terminal_view() {
            let mut groups = self.activity.groups(
                &self.tasks,
                self.tasks.iter().enumerate().filter_map(|(index, task)| {
                    (self.view.includes(task, self.today) && self.filters.matches(task))
                        .then_some(index)
                }),
            );
            if let Some(motion) = self.motion.as_ref().filter(|motion| motion.leaving)
                && let Some(index) = self.tasks.iter().position(|task| {
                    motion.before.same_position(task) && self.filters.matches(task)
                })
            {
                for (group, old_group) in self
                    .entries
                    .split(|entry| matches!(entry, appearance::Entry::Activity { .. }))
                    .skip(1)
                    .enumerate()
                {
                    if let Some(position) = old_group
                        .iter()
                        .position(|entry| entry.task_index() == Some(index))
                    {
                        if let Some(group) = groups.get_mut(group) {
                            group.insert(position.min(group.len()), index);
                        } else {
                            groups.push(vec![index]);
                        }
                        break;
                    }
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
                .motion
                .as_ref()
                .filter(|motion| {
                    motion.before.same_position(task)
                        && self.view.includes(&motion.before, self.today)
                })
                .map(|motion| &motion.before);
            if (before.is_none() && !self.view.includes(task, self.today))
                || !self.filters.matches(task)
            {
                continue;
            }
            let key = task_group(self.view, before.unwrap_or(task));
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
                && !self
                    .motion
                    .as_ref()
                    .is_some_and(|motion| motion.leaving && motion.before.same_position(task))
                && self.filters.matches(task))
            .then_some(index)
        })
    }

    fn completed_in_current_view(&self, task: &Task) -> bool {
        task.status == TaskMarker::Done
            && (completed_in_view(self.view, task, self.today, self.activity.time(task))
                || self
                    .completed
                    .iter()
                    .any(|(view, before)| *view == self.view && before.same_position(task)))
    }

    pub(super) fn terminal_view(&self) -> bool {
        terminal_view(self.view)
    }
}
