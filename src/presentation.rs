//! Presentation policy for task views.
//!
//! These rules decide how tasks are bucketed into sections, ordered and filtered, and which
//! statuses are terminal. They are policy over the task model, not rendering: nothing here needs a
//! GPUI window, so the rules can be verified with plain unit tests.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate};
use logseq_graph::domain::TaskMarker;

use crate::tasks::{DateKind, Horizon, OutlineEntry, Task, TaskId, View};

/// Ambiguous durable IDs must not create hierarchy edges or resolve to an arbitrary task.
pub fn task_lookup(tasks: &[Task]) -> HashMap<&TaskId, &Task> {
    let mut lookup = HashMap::new();
    for task in tasks {
        lookup
            .entry(task.id())
            .and_modify(|value| *value = None)
            .or_insert(Some(task));
    }
    lookup
        .into_iter()
        .filter_map(|(id, task)| Some((id, task?)))
        .collect()
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct TaskHierarchy {
    pub depth: usize,
    pub parent: Option<usize>,
    pub children: usize,
    pub progress: Option<(usize, usize)>,
}

/// Resolve visible task ancestry and direct-child progress once per list, not per row.
pub fn task_hierarchy(tasks: &[Task], visible: &[usize]) -> HashMap<usize, TaskHierarchy> {
    let identities = task_lookup(tasks);
    let visible_ids: HashMap<_, _> = visible
        .iter()
        .map(|&index| (tasks[index].id(), index))
        .collect();
    let parents: HashMap<_, _> = identities
        .values()
        .flat_map(|task| {
            task.outline()
                .iter()
                .filter_map(|entry| entry.task())
                .filter(|id| identities.contains_key(id))
                .map(move |id| (id, task.id()))
        })
        .collect();
    let mut hierarchy: HashMap<_, _> = visible
        .iter()
        .map(|&index| {
            let task = &tasks[index];
            let mut depth = 0;
            let mut parent = parents.get(task.id()).copied();
            let mut visible_parent = None;
            while let Some(id) = parent {
                if let Some(&index) = visible_ids.get(id) {
                    visible_parent.get_or_insert(index);
                    depth += 1;
                }
                parent = parents.get(id).copied();
            }
            let (done, total) = task
                .outline()
                .iter()
                .filter_map(|entry| identities.get(entry.task()?))
                .filter(|child| child.status != TaskMarker::Canceled)
                .fold((0, 0), |(done, total), child| {
                    (
                        done + usize::from(child.status == TaskMarker::Done),
                        total + 1,
                    )
                });
            (
                index,
                TaskHierarchy {
                    depth,
                    parent: visible_parent,
                    children: 0,
                    progress: (total > 0).then_some((done, total)),
                },
            )
        })
        .collect();
    for index in visible {
        if let Some(parent) = hierarchy[index].parent {
            hierarchy.get_mut(&parent).unwrap().children += 1;
        }
    }
    hierarchy
}

/// Keep each visible subtree together, in source order, in its root task's section.
pub fn nest_task_groups<G>(
    tasks: &[Task],
    groups: Vec<(G, Vec<usize>)>,
    hierarchy: &HashMap<usize, TaskHierarchy>,
) -> Vec<(G, Vec<usize>)> {
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for (&index, node) in hierarchy {
        if let Some(parent) = node.parent {
            children.entry(parent).or_default().push(index);
        }
    }
    for children in children.values_mut() {
        children.sort_by_key(|&index| tasks[index].block_position());
    }
    groups
        .into_iter()
        .filter_map(|(group, indices)| {
            let mut nested = Vec::new();
            for root in indices
                .into_iter()
                .filter(|index| hierarchy[index].parent.is_none())
            {
                let mut pending = vec![root];
                while let Some(index) = pending.pop() {
                    nested.push(index);
                    if let Some(children) = children.get(&index) {
                        pending.extend(children.iter().rev().copied());
                    }
                }
            }
            (!nested.is_empty()).then_some((group, nested))
        })
        .collect()
}

/// One line of a row's nested outline, as the task list previews it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewLine {
    /// A note's own prose, or the title of a nested task that has no row in this list.
    pub text: String,
    /// Nesting depth relative to the row's own block: a direct child is `1`.
    pub level: u32,
    /// The task this line stands for, when it has no row of its own in this list.
    pub task: Option<usize>,
    /// Position in the page's source outline, in the same units as a task's block position.
    pub position: u64,
}

/// The nested bullets each row previews, keyed by the row's index in `tasks`.
///
/// A row previews its whole outline except the subtrees that have rows of their own in the same
/// list: those rows carry their own content, and repeating it here would show one task twice. A
/// nested task without a row is previewed instead, so a view that lists a parent but not the
/// children under it — a started parent whose subtasks live in another view — still shows what is
/// written there instead of dropping it.
pub fn row_previews(tasks: &[Task], rows: &[usize]) -> HashMap<usize, Vec<PreviewLine>> {
    // A durable id appearing twice names no task, exactly as the hierarchy resolves it.
    let mut by_id: HashMap<&TaskId, Option<usize>> = HashMap::new();
    for (index, task) in tasks.iter().enumerate() {
        by_id
            .entry(task.id())
            .and_modify(|slot| *slot = None)
            .or_insert(Some(index));
    }
    let listed: HashSet<&TaskId> = rows.iter().map(|&index| tasks[index].id()).collect();
    rows.iter()
        .map(|&index| {
            let mut lines = Vec::new();
            let mut pending: Vec<(&OutlineEntry, u32)> = tasks[index]
                .outline()
                .iter()
                .rev()
                .map(|entry| (entry, 0))
                .collect();
            while let Some((entry, offset)) = pending.pop() {
                // The subtree has a row here; that row is the one place to show it.
                if entry.task().is_some_and(|id| listed.contains(id)) {
                    continue;
                }
                let level = offset + entry.bullet().level();
                let child = entry.task().and_then(|id| by_id.get(id)).copied().flatten();
                lines.push(PreviewLine {
                    text: match child {
                        Some(child) => tasks[child].title.clone(),
                        None => entry.bullet().text().to_owned(),
                    },
                    level,
                    task: child,
                    position: entry.block_position(),
                });
                if let Some(child) = child {
                    pending.extend(
                        tasks[child]
                            .outline()
                            .iter()
                            .rev()
                            .map(|entry| (entry, level)),
                    );
                }
            }
            (index, lines)
        })
        .collect()
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CalendarMode {
    Month,
    Week,
}

impl CalendarMode {
    pub fn weeks(self, date: NaiveDate) -> Vec<[Option<NaiveDate>; 7]> {
        match self {
            Self::Month => calendar_weeks(date),
            Self::Week => vec![calendar_week(date)],
        }
    }

    pub fn step(self, date: NaiveDate, next: bool) -> Option<NaiveDate> {
        match (self, next) {
            (Self::Month, true) => date.checked_add_months(Months::new(1)),
            (Self::Month, false) => date.checked_sub_months(Months::new(1)),
            (Self::Week, true) => {
                calendar_week(date)[6]?.succ_opt()?;
                Some(
                    date.checked_add_days(Days::new(7))
                        .unwrap_or(NaiveDate::MAX),
                )
            }
            (Self::Week, false) => {
                calendar_week(date)[0]?.pred_opt()?;
                Some(
                    date.checked_sub_days(Days::new(7))
                        .unwrap_or(NaiveDate::MIN),
                )
            }
        }
    }
}

pub fn calendar_week(date: NaiveDate) -> [Option<NaiveDate>; 7] {
    let weekday = date.weekday().num_days_from_monday() as usize;
    std::array::from_fn(|column| {
        let offset = Days::new(column.abs_diff(weekday) as u64);
        if column < weekday {
            date.checked_sub_days(offset)
        } else {
            date.checked_add_days(offset)
        }
    })
}

pub fn calendar_weeks(month: NaiveDate) -> Vec<[Option<NaiveDate>; 7]> {
    let first = month.with_day(1).expect("first day of month");
    let start = first.weekday().num_days_from_monday();
    let week_count = (start + first.num_days_in_month() as u32).div_ceil(7);
    (0..week_count)
        .map(|week| {
            std::array::from_fn(|weekday| {
                let offset = week * 7 + weekday as u32;
                if offset >= start {
                    first.checked_add_days(Days::new(u64::from(offset - start)))
                } else {
                    first.checked_sub_days(Days::new(u64::from(start - offset)))
                }
            })
        })
        .collect()
}

pub fn calendar_shows(task: &Task) -> bool {
    task.is_active() || task.status == TaskMarker::Done
}

pub fn calendar_buckets<'a>(
    tasks: impl Iterator<Item = (usize, &'a Task)>,
) -> BTreeMap<NaiveDate, Vec<(usize, DateKind)>> {
    let mut days = BTreeMap::<_, Vec<_>>::new();
    for (index, task) in tasks.filter(|(_, task)| calendar_shows(task)) {
        for (day, kind) in task.calendar_dates() {
            days.entry(day).or_default().push((index, kind));
        }
    }
    for tasks in days.values_mut() {
        tasks.sort_by_key(|&(_, kind)| kind);
    }
    days
}

/// Task markers in status menu order.
pub const STATUS_ORDER: [TaskMarker; 8] = [
    TaskMarker::Todo,
    TaskMarker::Doing,
    TaskMarker::Now,
    TaskMarker::Later,
    TaskMarker::Waiting,
    TaskMarker::InProgress,
    TaskMarker::Done,
    TaskMarker::Canceled,
];

/// The section a task belongs to inside a view.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Group {
    Overdue,
    DueSoon,
    Working,
    Today,
    Date(NaiveDate),
    Month(NaiveDate),
    Page,
    Activity,
}

/// The group `task` is shown in while `view` is selected.
pub fn task_group(view: View, task: &Task, today: NaiveDate, horizon: Horizon) -> Group {
    match view {
        View::Today if View::Overdue.matches_date(task, today, horizon) => Group::Overdue,
        View::Today
            if view
                .matching_date(task, today, horizon)
                .is_some_and(|(date, _)| horizon.is_due_soon(date, today)) =>
        {
            Group::DueSoon
        }
        View::Today if task.is_working() => Group::Working,
        View::Today => Group::Today,
        View::Upcoming => task.effective_date().map_or(Group::Page, Group::Date),
        View::Someday => task
            .effective_date()
            .and_then(|date| date.with_day(1))
            .map_or(Group::Page, Group::Month),
        _ => Group::Page,
    }
}

/// The status the working-status shortcut switches `marker` to, when it has one.
pub fn work_status(marker: TaskMarker) -> Option<TaskMarker> {
    Some(match marker {
        TaskMarker::Todo => TaskMarker::Doing,
        TaskMarker::Doing => TaskMarker::Todo,
        TaskMarker::Later => TaskMarker::Now,
        TaskMarker::Now => TaskMarker::Later,
        _ => return None,
    })
}

impl View {
    /// Whether a planning view shows a separate section for finished work.
    ///
    /// A finished task needs a day to belong to, so only views that pin a bounded set of days can
    /// list one: Today is a single day, and Upcoming answers one day per group. Overdue and
    /// Someday span every day before or after today, so a completion listed there by its planned
    /// date never leaves, and the view fills with everything ever finished instead of the work
    /// that is left. Today already logs the day's completions, so those open-ended views stay
    /// active-work only.
    pub fn lists_completed(self) -> bool {
        matches!(self, Self::Today | Self::Upcoming)
    }
}

/// Whether `task` counts as completed in `view`.
///
/// The Today view only counts a completion recorded today, while a view that pins a day goes by
/// the planned date. Views that span an open range list no finished work at all; see
/// [`View::lists_completed`]. `completed_at` is the completion instant in microseconds since the
/// Unix epoch.
pub fn completed_in_view(
    view: View,
    task: &Task,
    today: NaiveDate,
    completed_at: Option<i64>,
    horizon: Horizon,
) -> bool {
    if view == View::Today {
        completed_at
            .and_then(DateTime::from_timestamp_micros)
            .is_some_and(|time| time.with_timezone(&Local).date_naive() == today)
    } else {
        view.lists_completed() && view.matches_date(task, today, horizon)
    }
}

/// Whether `view` lists finished tasks, which are grouped by completion activity.
pub fn terminal_view(view: View) -> bool {
    matches!(
        view,
        View::Completed
            | View::Status(TaskMarker::Done | TaskMarker::Canceled | TaskMarker::Cancelled)
    )
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;
    use logseq_graph::domain::PlanningKind;

    use super::*;
    use crate::tasks::TaskStore;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn today() -> NaiveDate {
        day(2026, 12, 1)
    }

    /// The windows most tests read with: the app's own. Window-specific tests call the real
    /// functions with their own horizon.
    fn horizon() -> Horizon {
        Horizon::default()
    }

    fn task_group(view: View, task: &Task, today: NaiveDate) -> Group {
        super::task_group(view, task, today, horizon())
    }

    fn completed_in_view(
        view: View,
        task: &Task,
        today: NaiveDate,
        completed_at: Option<i64>,
    ) -> bool {
        super::completed_in_view(view, task, today, completed_at, horizon())
    }

    /// Loads one synthetic page and returns the tasks in it. The returned directory keeps the graph
    /// alive while the tasks are used.
    fn load(source: &str) -> (tempfile::TempDir, Vec<Task>) {
        load_pages(&[("pages/Tasks.md", source)])
    }

    fn load_pages(pages: &[(&str, &str)]) -> (tempfile::TempDir, Vec<Task>) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        for (path, source) in pages {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, source).unwrap();
        }
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let tasks = store.list(today(), false).unwrap();
        (tmp, tasks)
    }

    fn task<'a>(tasks: &'a [Task], title: &str) -> &'a Task {
        tasks.iter().find(|task| task.title == title).unwrap()
    }

    fn local_instant(day: NaiveDate, hour: u32) -> i64 {
        Local
            .from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .timestamp_micros()
    }

    #[test]
    fn hierarchy_keeps_filtered_children_at_root_and_counts_direct_progress() {
        let (_tmp, tasks) = load(concat!(
            "- TODO Parent\n",
            "  - Note\n",
            "    - TODO Child\n",
            "      - DONE Grandchild\n",
            "  - DONE Sibling\n",
            "  - CANCELED Dropped\n",
        ));
        let indices: HashMap<_, _> = tasks
            .iter()
            .enumerate()
            .map(|(i, task)| (task.title.as_str(), i))
            .collect();
        let all = task_hierarchy(&tasks, &(0..tasks.len()).collect::<Vec<_>>());
        assert_eq!(all[&indices["Parent"]].progress, Some((1, 2)));
        assert_eq!(all[&indices["Child"]].progress, Some((1, 1)));
        assert_eq!(all[&indices["Grandchild"]].depth, 2);
        let filtered = task_hierarchy(&tasks, &[indices["Child"], indices["Grandchild"]]);
        assert_eq!(filtered[&indices["Child"]].depth, 0);
        assert_eq!(filtered[&indices["Grandchild"]].depth, 1);
        assert_eq!(filtered[&indices["Grandchild"]].progress, None);
    }

    #[test]
    fn hierarchy_handles_ambiguous_task_ids() {
        let (_tmp, tasks) = load(concat!(
            "- TODO Parent\n  id:: 11111111-1111-1111-1111-111111111111\n",
            "  - TODO Child\n    id:: 11111111-1111-1111-1111-111111111111\n",
        ));
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].id(), tasks[1].id());
        assert!(task_lookup(&tasks).is_empty());
        let hierarchy = task_hierarchy(&tasks, &[0, 1]);
        assert_eq!(hierarchy[&0], TaskHierarchy::default());
        assert_eq!(hierarchy[&1], TaskHierarchy::default());
    }

    #[test]
    fn nested_groups_keep_subtrees_in_source_order_under_the_root_section() {
        let (_tmp, tasks) = load(
            "- TODO Parent\n  - TODO First\n    - DOING Grandchild\n  - DOING Second\n- DOING Other\n",
        );
        let indices: HashMap<_, _> = tasks
            .iter()
            .enumerate()
            .map(|(i, task)| (task.title.as_str(), i))
            .collect();
        let hierarchy = task_hierarchy(&tasks, &(0..tasks.len()).collect::<Vec<_>>());
        let groups = nest_task_groups(
            &tasks,
            vec![
                (
                    Group::Working,
                    vec![indices["Grandchild"], indices["Second"], indices["Other"]],
                ),
                (Group::Today, vec![indices["Parent"], indices["First"]]),
            ],
            &hierarchy,
        );
        let titles: Vec<_> = groups
            .iter()
            .map(|(group, indices)| {
                (
                    *group,
                    indices
                        .iter()
                        .map(|&i| tasks[i].title.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            titles,
            vec![
                (Group::Working, vec!["Other"]),
                (
                    Group::Today,
                    vec!["Parent", "First", "Grandchild", "Second"]
                )
            ]
        );
        assert_eq!(hierarchy[&indices["Parent"]].children, 2);
        assert_eq!(
            hierarchy[&indices["Grandchild"]].parent,
            Some(indices["First"])
        );
        let filtered = task_hierarchy(&tasks, &[indices["Parent"], indices["Grandchild"]]);
        assert_eq!(filtered[&indices["Grandchild"]].depth, 1);
        assert_eq!(
            filtered[&indices["Grandchild"]].parent,
            Some(indices["Parent"])
        );
    }

    #[test]
    fn a_row_previews_the_subtree_no_other_row_shows() {
        let (_tmp, tasks) = load(concat!(
            "- TODO Parent\n",
            "  - Note one\n",
            "  - TODO Child\n",
            "    - Child note\n",
            "      - TODO Grandchild\n",
            "  - DONE Finished\n",
            "    - Finished note\n",
            "  - Note two\n",
        ));
        let index = |title: &str| tasks.iter().position(|task| task.title == title).unwrap();
        let lines = |rows: &[&str], parent: &str| {
            let rows = rows.iter().map(|title| index(title)).collect::<Vec<_>>();
            let previews = row_previews(&tasks, &rows);
            previews[&index(parent)]
                .iter()
                .map(|line| (line.text.clone(), line.level, line.task))
                .collect::<Vec<_>>()
        };
        // Every task has a row of its own: a row previews only the notes beside those rows.
        assert_eq!(
            lines(&["Parent", "Child", "Grandchild", "Finished"], "Parent"),
            [
                ("Note one".to_owned(), 1, None),
                ("Note two".to_owned(), 1, None),
            ]
        );
        // Only the parent has a row: the tasks no view lists here, and the notes under them, come
        // along in source order instead of vanishing.
        assert_eq!(
            lines(&["Parent"], "Parent"),
            [
                ("Note one".to_owned(), 1, None),
                ("Child".to_owned(), 1, Some(index("Child"))),
                ("Child note".to_owned(), 2, None),
                ("Grandchild".to_owned(), 3, Some(index("Grandchild"))),
                ("Finished".to_owned(), 1, Some(index("Finished"))),
                ("Finished note".to_owned(), 2, None),
                ("Note two".to_owned(), 1, None),
            ]
        );
        // A visible task owns its whole subtree, so the parent does not repeat the notes under it;
        // a task still listed nowhere keeps its preview line.
        assert_eq!(
            lines(&["Parent", "Child"], "Parent"),
            [
                ("Note one".to_owned(), 1, None),
                ("Finished".to_owned(), 1, Some(index("Finished"))),
                ("Finished note".to_owned(), 2, None),
                ("Note two".to_owned(), 1, None),
            ]
        );
        let child = index("Child");
        assert_eq!(
            row_previews(&tasks, &[index("Parent"), child])[&child],
            [
                PreviewLine {
                    text: "Child note".to_owned(),
                    level: 1,
                    task: None,
                    position: tasks[child].outline()[0].block_position(),
                },
                PreviewLine {
                    text: "Grandchild".to_owned(),
                    level: 2,
                    task: Some(index("Grandchild")),
                    position: tasks[index("Grandchild")].block_position(),
                },
            ]
        );
    }

    #[test]
    fn task_nesting_has_no_fixed_presentation_depth_limit() {
        let source: String = (0..64)
            .map(|level| format!("{}- TODO Level {level}\n", "  ".repeat(level)))
            .collect();
        let (_tmp, tasks) = load(&source);
        assert_eq!(tasks.len(), 64);
        let visible: Vec<_> = (0..tasks.len()).rev().collect();
        let hierarchy = task_hierarchy(&tasks, &visible);
        let groups = nest_task_groups(&tasks, vec![(Group::Page, visible)], &hierarchy);
        let nested = &groups[0].1;
        for (depth, &index) in nested.iter().enumerate() {
            assert_eq!(hierarchy[&index].depth, depth);
            assert_eq!(tasks[index].title, format!("Level {depth}"));
        }
    }

    #[test]
    fn calendar_weeks_start_on_monday_and_cover_the_month() {
        let january = calendar_weeks(day(2027, 1, 16));
        assert_eq!(january[0][0], Some(day(2026, 12, 28)));
        assert_eq!(january[4][6], Some(day(2027, 1, 31)));
        assert_eq!(january.len(), 5);

        let leap_february = calendar_weeks(day(2028, 2, 29));
        assert_eq!(leap_february[4][1], Some(day(2028, 2, 29)));
        assert_eq!(leap_february[4][2], Some(day(2028, 3, 1)));
        assert_eq!(calendar_weeks(day(2026, 8, 1)).len(), 6);
        assert_eq!(calendar_weeks(day(2027, 2, 1)).len(), 4);
    }

    #[test]
    fn calendar_week_steps_across_month_and_year_boundaries() {
        let date = day(2027, 1, 1);
        let week = calendar_week(date);
        assert_eq!(week[0], Some(day(2026, 12, 28)));
        assert_eq!(week[6], Some(day(2027, 1, 3)));
        let next = CalendarMode::Week.step(date, true).unwrap();
        let previous = CalendarMode::Week.step(date, false).unwrap();
        assert_eq!(next, day(2027, 1, 8));
        assert_eq!(previous, day(2026, 12, 25));
        assert_eq!(calendar_week(next)[0], Some(day(2027, 1, 4)));
        assert_eq!(calendar_week(previous)[6], Some(day(2026, 12, 27)));
        assert_eq!(CalendarMode::Week.step(NaiveDate::MAX, true), None);
        assert_eq!(CalendarMode::Week.step(NaiveDate::MIN, false), None);
    }

    #[test]
    fn calendar_month_steps_preserve_the_anchor_day_when_possible() {
        let date = day(2026, 12, 22);
        assert_eq!(CalendarMode::Month.step(date, true), Some(day(2027, 1, 22)));
        assert_eq!(
            CalendarMode::Month.step(date, false),
            Some(day(2026, 11, 22))
        );
        assert_eq!(
            CalendarMode::Month.step(day(2027, 1, 31), true),
            Some(day(2027, 2, 28))
        );
    }

    #[test]
    fn calendar_buckets_use_both_dates_but_count_a_same_day_deadline_once() {
        let (_graph, tasks) = load_pages(&[
            (
                "pages/Tasks.md",
                concat!(
                    "- TODO separate dates\n",
                    "  SCHEDULED: <2026-12-07 Mon>\n",
                    "  DEADLINE: <2026-12-01 Tue>\n",
                    "- DOING same day\n",
                    "  SCHEDULED: <2026-12-07 Mon>\n",
                    "  DEADLINE: <2026-12-07 Mon>\n",
                    "- TODO undated\n",
                    "- DONE completed\n",
                    "  DEADLINE: <2026-12-07 Mon>\n",
                    "- CANCELED canceled\n",
                    "  DEADLINE: <2026-12-07 Mon>\n",
                ),
            ),
            ("journals/2026_12_01.md", "- TODO journal day\n"),
        ]);
        let buckets = calendar_buckets(tasks.iter().enumerate());
        let entries = |date| {
            buckets[&date]
                .iter()
                .map(|&(index, kind)| (tasks[index].title.as_str(), kind))
                .collect::<Vec<_>>()
        };
        let seventh = day(2026, 12, 7);
        assert_eq!(buckets.len(), 2);
        assert_eq!(
            entries(today()),
            [
                ("separate dates", DateKind::Deadline),
                ("journal day", DateKind::Written),
            ]
        );
        assert_eq!(
            entries(seventh),
            [
                ("same day", DateKind::Deadline),
                ("completed", DateKind::Deadline),
                ("separate dates", DateKind::Scheduled),
            ]
        );
    }

    #[test]
    fn today_groups_put_working_tasks_before_the_days_tasks() {
        let (_graph, tasks) = load(include_str!("../fixtures/demo/pages/Studio.md"));
        let mut grouped = tasks
            .into_iter()
            .filter(|task| View::Today.includes(task, today(), horizon()))
            .map(|task| (task_group(View::Today, &task, today()), task.title))
            .collect::<Vec<_>>();
        grouped.sort_by_key(|(group, _)| *group);
        assert_eq!(
            grouped
                .iter()
                .map(|(group, title)| (*group, title.as_str()))
                .collect::<Vec<_>>(),
            [
                (Group::Overdue, "Book a room for the design review"),
                (Group::Working, "Review the onboarding copy"),
                (Group::Today, "Send the homepage mockups"),
                (Group::Today, "Water the studio plants"),
            ]
        );
    }

    #[test]
    fn journal_day_plans_a_task_until_it_is_scheduled() {
        let (_graph, tasks) = load_pages(&[
            ("pages/Tasks.md", "- TODO undated page task\n"),
            (
                "journals/2026_11_30.md",
                concat!(
                    "- TODO yesterday\n",
                    "- TODO rescheduled\n  SCHEDULED: <2026-12-05 Sat>\n",
                    "- TODO deadline only\n  DEADLINE: <2026-12-03 Thu>\n",
                ),
            ),
            ("journals/2026_12_01.md", "- Notes\n  - TODO today\n"),
            (
                "journals/2026_12_03.md",
                "- TODO upcoming\n- DOING working ahead\n- DONE finished\n",
            ),
            ("journals/2026_12_16.md", "- TODO someday\n"),
        ]);
        let views = |title| {
            View::PLANNING
                .into_iter()
                .filter(|view| view.includes(task(&tasks, title), today(), horizon()))
                .collect::<Vec<_>>()
        };

        assert_eq!(views("undated page task"), [View::Anytime]);
        assert_eq!(views("yesterday"), [View::Today, View::Overdue]);
        assert_eq!(views("today"), [View::Today]);
        assert_eq!(views("upcoming"), [View::Today, View::Upcoming]);
        assert_eq!(views("working ahead"), [View::Today, View::Upcoming]);
        assert_eq!(views("someday"), [View::Someday]);
        assert_eq!(views("rescheduled"), [View::Upcoming]);
        // A deadline no longer overrides the journal day: the task belongs to where it was written.
        assert_eq!(views("deadline only"), [View::Today, View::Overdue]);
        assert!(views("finished").is_empty());

        let todays_task = task(&tasks, "today");
        assert_eq!(todays_task.date(PlanningKind::Scheduled), None);
        assert_eq!(todays_task.date(PlanningKind::Deadline), None);
        assert_eq!(
            task(&tasks, "deadline only").effective_date(),
            Some(day(2026, 11, 30))
        );
        assert_eq!(
            View::Overdue.matching_date(task(&tasks, "deadline only"), today(), horizon()),
            Some((day(2026, 11, 30), DateKind::Written))
        );
        for (view, title, group) in [
            (View::Today, "yesterday", Group::Overdue),
            (View::Today, "today", Group::Today),
            (View::Today, "working ahead", Group::DueSoon),
            (View::Upcoming, "upcoming", Group::Date(day(2026, 12, 3))),
            (View::Upcoming, "rescheduled", Group::Date(day(2026, 12, 5))),
            (View::Someday, "someday", Group::Month(day(2026, 12, 1))),
        ] {
            assert_eq!(task_group(view, task(&tasks, title), today()), group);
        }
    }

    #[test]
    fn planning_views_identify_the_matching_date() {
        let (_graph, tasks) = load_pages(&[(
            "journals/2026_11_30.md",
            concat!(
                "- TODO planned first\n  SCHEDULED: <2026-12-01 Tue> DEADLINE: <2026-12-05 Sat>\n",
                "- TODO due first\n  SCHEDULED: <2026-12-05 Sat> DEADLINE: <2026-12-03 Thu>\n",
                "- TODO same day\n  SCHEDULED: <2026-12-03 Thu> DEADLINE: <2026-12-03 Thu>\n",
                "- DOING working later\n  SCHEDULED: <2026-12-05 Sat>\n",
            ),
        )]);
        let matching =
            |view: View, title| view.matching_date(task(&tasks, title), today(), horizon());
        assert_eq!(
            matching(View::Today, "planned first"),
            Some((today(), DateKind::Scheduled))
        );
        for title in ["due first", "same day"] {
            for view in [View::Today, View::Upcoming] {
                assert_eq!(
                    matching(view, title),
                    Some((day(2026, 12, 3), DateKind::Deadline))
                );
            }
        }
        assert!(View::Today.includes(task(&tasks, "working later"), today(), horizon()));
        assert_eq!(matching(View::Today, "working later"), None);
        assert_eq!(
            matching(View::Upcoming, "working later"),
            Some((day(2026, 12, 5), DateKind::Scheduled))
        );
    }

    #[test]
    fn calendar_keeps_the_journal_day_of_a_task_it_was_written_on() {
        let (_graph, tasks) = load_pages(&[(
            "journals/2026_12_01.md",
            "- TODO pay the invoice\n  DEADLINE: <2026-12-10 Thu>\n",
        )]);
        let invoice = task(&tasks, "pay the invoice");
        assert!(View::Today.includes(invoice, today(), horizon()));
        assert!(!View::Upcoming.includes(invoice, today(), horizon()));

        let buckets = calendar_buckets(tasks.iter().enumerate());
        assert_eq!(buckets[&today()], [(0, DateKind::Written)]);
        assert_eq!(buckets[&day(2026, 12, 10)], [(0, DateKind::Deadline)]);
    }

    #[test]
    fn calendar_keeps_the_journal_day_after_a_task_is_rescheduled() {
        let (_graph, tasks) = load_pages(&[(
            "journals/2026_11_30.md",
            "- TODO rescheduled\n  SCHEDULED: <2026-12-05 Sat>\n",
        )]);
        let rescheduled = task(&tasks, "rescheduled");
        assert!(!View::Today.includes(rescheduled, today(), horizon()));

        let buckets = calendar_buckets(tasks.iter().enumerate());
        assert_eq!(buckets[&day(2026, 11, 30)], [(0, DateKind::Written)]);
        assert_eq!(buckets[&day(2026, 12, 5)], [(0, DateKind::Scheduled)]);
    }

    #[test]
    fn calendar_counts_one_entry_when_the_journal_day_is_also_a_plan_or_deadline() {
        let (_graph, tasks) = load_pages(&[
            (
                "journals/2026_12_01.md",
                concat!(
                    "- TODO written and due\n",
                    "  DEADLINE: <2026-12-01 Tue>\n",
                    "- TODO written and planned\n",
                    "  SCHEDULED: <2026-12-01 Tue>\n",
                ),
            ),
            ("journals/2026_12_07.md", "- TODO written only\n"),
        ]);
        let buckets = calendar_buckets(tasks.iter().enumerate());
        assert_eq!(
            buckets[&today()],
            [(0, DateKind::Deadline), (1, DateKind::Scheduled)]
        );
        assert_eq!(buckets[&day(2026, 12, 7)], [(2, DateKind::Written)]);
    }

    #[test]
    fn today_completed_requires_a_completion_timestamp_from_today() {
        let (_graph, tasks) = load(concat!(
            "- DONE completed today\n",
            "  SCHEDULED: <2021-10-21 Thu>\n",
            "  :LOGBOOK:\n",
            "  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 09:00]\n",
            "  :END:\n",
            "- DONE completed yesterday\n",
            "  SCHEDULED: <2021-10-21 Thu>\n",
            "  :LOGBOOK:\n",
            "  * State \"DONE\" from \"TODO\" [2026-11-30 Mon 09:00]\n",
            "  :END:\n",
            "- DONE planned today without a completion time\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
        ));
        let visible = tasks
            .iter()
            .filter(|task| completed_in_view(View::Today, task, today(), task.logbook_time()))
            .map(|task| task.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(visible, ["completed today"]);
        let yesterday = task(&tasks, "completed yesterday");
        // Overdue keeps work that is left. A finished task is not waiting there any more, however
        // long ago it was planned: it stays in the DONE status view's activity log.
        assert!(!completed_in_view(View::Overdue, yesterday, today(), None));
    }

    #[test]
    fn status_order_keeps_logseq_markers() {
        assert_eq!(
            STATUS_ORDER.map(TaskMarker::as_str),
            [
                "TODO",
                "DOING",
                "NOW",
                "LATER",
                "WAITING",
                "IN-PROGRESS",
                "DONE",
                "CANCELED",
            ]
        );
    }

    #[test]
    fn work_status_maps_every_marker() {
        for marker in TaskMarker::ALL {
            let expected = match marker {
                TaskMarker::Todo => Some(TaskMarker::Doing),
                TaskMarker::Doing => Some(TaskMarker::Todo),
                TaskMarker::Now => Some(TaskMarker::Later),
                TaskMarker::Later => Some(TaskMarker::Now),
                TaskMarker::Waiting
                | TaskMarker::Wait
                | TaskMarker::Done
                | TaskMarker::Canceled
                | TaskMarker::Cancelled
                | TaskMarker::InProgress => None,
            };
            assert_eq!(work_status(marker), expected, "{marker:?}");
        }
    }

    #[test]
    fn completed_in_view_today_needs_a_completion_timestamp_from_today() {
        let (_graph, tasks) = load("- DONE finished\n  SCHEDULED: <2021-10-21 Thu>\n");
        let finished = &tasks[0];
        assert!(completed_in_view(
            View::Today,
            finished,
            today(),
            Some(local_instant(today(), 12))
        ));
        assert!(!completed_in_view(
            View::Today,
            finished,
            today(),
            Some(local_instant(day(2026, 11, 30), 12))
        ));
        assert!(!completed_in_view(View::Today, finished, today(), None));
    }

    #[test]
    fn completed_in_view_keeps_only_views_that_pin_a_day() {
        let (_graph, tasks) = load(concat!(
            "- DONE overdue\n",
            "  SCHEDULED: <2021-10-21 Thu>\n",
            "- DONE planned today\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
            "- DONE planned in two weeks\n",
            "  SCHEDULED: <2026-12-10 Thu>\n",
            "- DONE planned far out\n",
            "  SCHEDULED: <2027-03-01 Mon>\n",
        ));
        let titles = |views: &[View]| {
            tasks
                .iter()
                .filter(|task| {
                    views
                        .iter()
                        .any(|&view| completed_in_view(view, task, today(), None))
                })
                .map(|task| task.title.as_str())
                .collect::<Vec<_>>()
        };
        // Today is one day and Upcoming pins a day per group; nothing else pins a day at all.
        assert_eq!(
            View::PLANNING
                .into_iter()
                .filter(|view| view.lists_completed())
                .collect::<Vec<_>>(),
            [View::Today, View::Upcoming]
        );
        // Overdue and Someday span every day before or after today, so a completion listed there
        // by its planned date would never leave and the view would fill with finished work.
        for view in [View::Overdue, View::Someday, View::Anytime, View::Calendar] {
            let completed = tasks
                .iter()
                .filter(|task| {
                    completed_in_view(view, task, today(), Some(local_instant(today(), 12)))
                })
                .count();
            assert_eq!(completed, 0, "{view:?} lists finished work");
        }
        // Upcoming keeps a task finished ahead of the day it was planned for.
        assert_eq!(titles(&[View::Upcoming]), ["planned in two weeks"]);
        // A status view matches by status, not by date, so its tasks are never listed by date.
        assert_eq!(
            titles(&[View::Status(TaskMarker::Done)]),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn upcoming_groups_tasks_by_their_planned_day() {
        let (_graph, tasks) = load(concat!(
            "- TODO soon\n",
            "  SCHEDULED: <2026-12-04 Fri>\n",
            "- TODO sooner\n",
            "  SCHEDULED: <2026-12-02 Wed>\n",
            "- TODO later\n",
            "  SCHEDULED: <2026-12-10 Thu>\n",
        ));
        let mut grouped = tasks
            .iter()
            .filter(|task| View::Upcoming.includes(task, today(), horizon()))
            .map(|task| {
                (
                    task_group(View::Upcoming, task, today()),
                    task.title.as_str(),
                )
            })
            .collect::<Vec<_>>();
        grouped.sort();
        assert_eq!(
            grouped,
            [
                (Group::Date(day(2026, 12, 2)), "sooner"),
                (Group::Date(day(2026, 12, 4)), "soon"),
                (Group::Date(day(2026, 12, 10)), "later"),
            ]
        );
    }

    #[test]
    fn someday_groups_tasks_by_the_first_of_their_month() {
        let (_graph, tasks) = load(concat!(
            "- TODO january\n",
            "  SCHEDULED: <2027-01-15 Fri>\n",
            "- TODO february\n",
            "  SCHEDULED: <2027-02-03 Wed>\n",
        ));
        let mut grouped = tasks
            .iter()
            .filter(|task| View::Someday.includes(task, today(), horizon()))
            .map(|task| {
                (
                    task_group(View::Someday, task, today()),
                    task.title.as_str(),
                )
            })
            .collect::<Vec<_>>();
        grouped.sort();
        assert_eq!(
            grouped,
            [
                (Group::Month(day(2027, 1, 1)), "january"),
                (Group::Month(day(2027, 2, 1)), "february"),
            ]
        );
    }

    #[test]
    fn task_group_falls_back_to_the_page_without_a_planning_date() {
        let (_graph, tasks) = load("- TODO undated\n");
        let undated = &tasks[0];
        assert_eq!(task_group(View::Upcoming, undated, today()), Group::Page);
        assert_eq!(task_group(View::Someday, undated, today()), Group::Page);
        assert_eq!(task_group(View::Overdue, undated, today()), Group::Page);
        assert_eq!(task_group(View::Anytime, undated, today()), Group::Page);
        assert_eq!(
            task_group(View::Status(TaskMarker::Todo), undated, today()),
            Group::Page
        );
    }

    #[test]
    fn today_puts_overdue_and_due_soon_before_working_and_the_days_tasks() {
        let (_graph, tasks) = load(concat!(
            "- TODO dated today\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
            "- DOING working\n",
            "- WAIT overdue\n",
            "  DEADLINE: <2026-11-30 Mon>\n",
            "- DOING overdue and working\n",
            "  SCHEDULED: <2026-11-30 Mon> DEADLINE: <2026-12-01 Tue>\n",
            "- TODO due soon\n",
            "  SCHEDULED: <2026-12-06 Sun> DEADLINE: <2026-12-03 Thu>\n",
        ));
        assert_eq!(
            task_group(View::Today, task(&tasks, "working"), today()),
            Group::Working
        );
        assert_eq!(
            task_group(View::Today, task(&tasks, "dated today"), today()),
            Group::Today
        );
        for title in ["overdue", "overdue and working"] {
            let task = task(&tasks, title);
            assert!(View::Today.includes(task, today(), horizon()));
            assert!(View::Overdue.includes(task, today(), horizon()));
            assert_eq!(task_group(View::Today, task, today()), Group::Overdue);
        }
        assert_eq!(
            task_group(View::Today, task(&tasks, "due soon"), today()),
            Group::DueSoon
        );
        assert!(Group::Overdue < Group::DueSoon);
        assert!(Group::DueSoon < Group::Working);
        assert!(Group::Working < Group::Today);
    }

    #[test]
    fn today_only_looks_ahead_for_repeats_longer_than_a_day() {
        let (_graph, tasks) = load(concat!(
            "- TODO daily\n  SCHEDULED: <2026-12-02 Wed +1d>\n",
            "- DOING daily and working\n  DEADLINE: <2026-12-02 Wed ++1d>\n",
            "- TODO hourly\n  DEADLINE: <2026-12-02 Wed 09:00 .+3h>\n",
            "- TODO twenty-four hours\n  SCHEDULED: <2026-12-02 Wed 09:00 +24h>\n",
            "- TODO daily with warning\n  DEADLINE: <2026-12-02 Wed +1d/1d>\n",
            "- TODO twenty-five hours\n  SCHEDULED: <2026-12-02 Wed 09:00 +25h>\n",
            "- TODO every other day\n  DEADLINE: <2026-12-03 Thu +2d>\n",
            "- TODO weekly\n  SCHEDULED: <2026-12-02 Wed .+1w>\n",
            "- TODO monthly\n  DEADLINE: <2026-12-03 Thu ++1m>\n",
        ));
        for title in [
            "daily",
            "daily and working",
            "hourly",
            "twenty-four hours",
            "daily with warning",
        ] {
            let task = task(&tasks, title);
            let due = day(2026, 12, 2);
            let late = day(2026, 12, 3);
            assert!(!View::Today.includes(task, today(), horizon()), "{title}");
            assert_eq!(View::Today.matching_date(task, today(), horizon()), None);
            assert_ne!(task_group(View::Today, task, today()), Group::DueSoon);
            assert!(View::Upcoming.includes(task, today(), horizon()), "{title}");
            assert!(View::Today.includes(task, due, horizon()), "{title}");
            assert!(View::Today.includes(task, late, horizon()), "{title}");
            assert_eq!(task_group(View::Today, task, late), Group::Overdue);
        }
        for title in ["twenty-five hours", "every other day", "weekly", "monthly"] {
            let task = task(&tasks, title);
            assert!(View::Today.includes(task, today(), horizon()), "{title}");
            assert_eq!(task_group(View::Today, task, today()), Group::DueSoon);
        }
    }

    #[test]
    fn terminal_view_covers_every_done_and_canceled_spelling() {
        for marker in [
            TaskMarker::Done,
            TaskMarker::Canceled,
            TaskMarker::Cancelled,
        ] {
            assert!(terminal_view(View::Status(marker)), "{marker:?}");
        }
        for marker in [
            TaskMarker::Todo,
            TaskMarker::Doing,
            TaskMarker::Now,
            TaskMarker::Later,
            TaskMarker::Waiting,
            TaskMarker::Wait,
            TaskMarker::InProgress,
        ] {
            assert!(!terminal_view(View::Status(marker)), "{marker:?}");
        }
        for view in View::PLANNING {
            assert!(!terminal_view(view));
        }
    }

    #[test]
    fn alternate_and_uppercase_file_markers_keep_their_workflow_status() {
        let (_graph, tasks) = load(concat!(
            "- WAIT blocked\n",
            "- CANCELLED dropped\n",
            "- IN-PROGRESS building\n",
            "- todo lowercase spelling is not a task\n",
            "- TODO\n",
        ));
        assert_eq!(tasks.len(), 3);
        let blocked = task(&tasks, "blocked");
        let dropped = task(&tasks, "dropped");
        let building = task(&tasks, "building");
        assert_eq!(blocked.status, TaskMarker::Wait);
        assert_eq!(dropped.status, TaskMarker::Cancelled);
        // The alternate spellings belong to their canonical status view.
        assert!(View::Status(TaskMarker::Waiting).includes(blocked, today(), horizon()));
        assert!(View::Status(TaskMarker::Wait).includes(blocked, today(), horizon()));
        assert!(View::Status(TaskMarker::Canceled).includes(dropped, today(), horizon()));
        assert!(terminal_view(View::Status(dropped.status)));
        assert!(!terminal_view(View::Status(building.status)));
        assert_eq!(work_status(blocked.status), None);
        assert_eq!(work_status(building.status), None);
    }

    #[test]
    fn idless_tasks_keep_hierarchy_progress_and_previews_without_durable_ids() {
        let source = concat!(
            "- TODO Parent\n",
            "  - Note one\n",
            "  - TODO Child\n",
            "    - Child note\n",
            "      - TODO Grandchild\n",
            "  - DONE Finished\n",
            "- TODO Twin\n",
            "- TODO Twin\n",
        );
        let (_tmp, tasks) = load(source);
        assert!(!source.contains("id::"));
        for task in &tasks {
            assert!(task.id().as_ref().starts_with("block:"), "{}", task.id());
            assert!(task.reference_id().starts_with("ephemeral:"));
        }
        let index = |title: &str| tasks.iter().position(|task| task.title == title).unwrap();
        let twins: Vec<_> = tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| task.title == "Twin")
            .collect();
        assert_eq!(twins.len(), 2);
        assert_ne!(twins[0].1.id(), twins[1].1.id());

        let visible: Vec<_> = (0..tasks.len()).collect();
        let hierarchy = task_hierarchy(&tasks, &visible);
        assert_eq!(hierarchy[&index("Parent")].progress, Some((1, 2)));
        assert_eq!(hierarchy[&index("Child")].progress, Some((0, 1)));
        assert_eq!(hierarchy[&index("Grandchild")].depth, 2);
        assert_eq!(hierarchy[&index("Grandchild")].parent, Some(index("Child")));
        for (index, _) in &twins {
            assert_eq!(hierarchy[index].depth, 0);
            assert_eq!(hierarchy[index].parent, None);
        }

        let grouped = nest_task_groups(&tasks, vec![(Group::Page, visible.clone())], &hierarchy);
        let order: Vec<_> = grouped[0]
            .1
            .iter()
            .map(|&i| tasks[i].title.as_str())
            .collect();
        assert_eq!(
            order,
            ["Parent", "Child", "Grandchild", "Finished", "Twin", "Twin"]
        );

        let previews = row_previews(&tasks, &visible);
        let parent_lines: Vec<_> = previews[&index("Parent")]
            .iter()
            .map(|line| (line.text.as_str(), line.level))
            .collect();
        assert_eq!(parent_lines, [("Note one", 1)]);
        let child_lines: Vec<_> = previews[&index("Child")]
            .iter()
            .map(|line| (line.text.as_str(), line.level))
            .collect();
        assert_eq!(child_lines, [("Child note", 1)]);

        // A title edit changes the hash id of the edited block only; a fresh load rebuilds
        // hierarchy edges from the ids it computes, so no stale edge survives.
        let edited = source.replace("TODO Child", "DOING Child, renamed");
        let (_tmp, reloaded) = load(&edited);
        assert!(
            !reloaded
                .iter()
                .any(|task| task.id() == tasks[index("Child")].id())
        );
        let hierarchy = task_hierarchy(&reloaded, &(0..reloaded.len()).collect::<Vec<_>>());
        let parent = reloaded
            .iter()
            .position(|task| task.title == "Parent")
            .unwrap();
        let child = reloaded
            .iter()
            .position(|task| task.title == "Child, renamed")
            .unwrap();
        let grandchild = reloaded
            .iter()
            .position(|task| task.title == "Grandchild")
            .unwrap();
        assert_eq!(hierarchy[&parent].progress, Some((1, 2)));
        assert_eq!(hierarchy[&child].progress, Some((0, 1)));
        assert_eq!(hierarchy[&grandchild].depth, 2);
    }
}
