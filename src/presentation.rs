//! Presentation policy for task views.
//!
//! These rules decide how tasks are bucketed into sections, ordered and filtered, and which
//! statuses are terminal. They are policy over the task model, not rendering: nothing here needs a
//! GPUI window, so the rules can be verified with plain unit tests.

use chrono::{DateTime, Datelike, Local, NaiveDate};
use logseq_graph::domain::TaskMarker;

use crate::tasks::{Task, View};

/// The status views the sidebar lists, in display order.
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
    Working,
    Today,
    Overdue,
    Date(NaiveDate),
    Month(NaiveDate),
    Page,
    Activity,
}

/// The group `task` is shown in while `view` is selected.
pub fn task_group(view: View, task: &Task, today: NaiveDate) -> Group {
    match view {
        View::Today if task.is_working() => Group::Working,
        View::Today if View::Overdue.matches_date(task, today) => Group::Overdue,
        View::Today => Group::Today,
        View::Upcoming => task.planning_date().map_or(Group::Page, Group::Date),
        View::Someday => task
            .planning_date()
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

/// Whether `task` counts as completed in `view`.
///
/// The Today view only counts a completion recorded today, while other views go by the planned
/// date. `completed_at` is the completion instant in microseconds since the Unix epoch.
pub fn completed_in_view(
    view: View,
    task: &Task,
    today: NaiveDate,
    completed_at: Option<i64>,
) -> bool {
    if view == View::Today {
        completed_at
            .and_then(DateTime::from_timestamp_micros)
            .is_some_and(|time| time.with_timezone(&Local).date_naive() == today)
    } else {
        view.matches_date(task, today)
    }
}

/// The status views with at least one task, in [`STATUS_ORDER`] order.
pub fn populated_statuses(count: impl Fn(View) -> usize) -> Vec<(View, usize)> {
    STATUS_ORDER
        .into_iter()
        .map(View::Status)
        .map(|view| (view, count(view)))
        .filter(|&(_, count)| count > 0)
        .collect()
}

/// Whether `view` lists finished tasks, which are grouped by completion activity.
pub fn terminal_view(view: View) -> bool {
    matches!(
        view,
        View::Status(TaskMarker::Done | TaskMarker::Canceled | TaskMarker::Cancelled)
    )
}

/// The task in `tasks` that corresponds to `previous` after an external refresh.
pub fn find_external_task(tasks: &[Task], previous: &Task) -> Option<usize> {
    if previous.durable() {
        return tasks.iter().position(|task| previous.same_position(task));
    }
    if let Some(index) = tasks
        .iter()
        .position(|task| previous.same_position(task) && previous.same_text(task))
    {
        return Some(index);
    }
    let mut matches = tasks.iter().enumerate().filter(|(_, task)| {
        !task.durable() && task.page() == previous.page() && previous.same_text(task)
    });
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;
    use crate::tasks::TaskStore;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn today() -> NaiveDate {
        day(2026, 12, 1)
    }

    /// Loads one synthetic page and returns the tasks in it. The returned directory keeps the graph
    /// alive while the tasks are used.
    fn load(source: &str) -> (tempfile::TempDir, Vec<Task>) {
        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        std::fs::write(pages.join("Tasks.md"), source).unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let tasks = store.list(today(), false).unwrap();
        (graph, tasks)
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
    fn today_groups_put_working_first_and_overdue_last() {
        let (_graph, tasks) = load(include_str!("../fixtures/demo/pages/Studio.md"));
        let mut grouped = tasks
            .into_iter()
            .filter(|task| View::Today.includes(task, today()))
            .map(|task| (task_group(View::Today, &task, today()), task.title))
            .collect::<Vec<_>>();
        grouped.sort_by_key(|(group, _)| *group);
        assert_eq!(
            grouped
                .iter()
                .map(|(group, title)| (*group, title.as_str()))
                .collect::<Vec<_>>(),
            [
                (Group::Working, "Review the onboarding copy"),
                (Group::Today, "Send the homepage mockups"),
                (Group::Today, "Water the studio plants"),
                (Group::Overdue, "Book a room for the design review"),
            ]
        );
    }

    #[test]
    fn sidebar_omits_zero_count_statuses() {
        let todo = View::Status(TaskMarker::Todo);
        let canceled = View::Status(TaskMarker::Canceled);
        assert_eq!(
            populated_statuses(|view| match view {
                view if view == todo => 3,
                view if view == canceled => 1,
                _ => 0,
            }),
            [(todo, 3), (canceled, 1)]
        );
        assert!(populated_statuses(|_| 0).is_empty());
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
        assert!(completed_in_view(View::Overdue, yesterday, today(), None));
    }

    #[test]
    fn populated_statuses_keep_status_order() {
        assert_eq!(
            populated_statuses(|view| match view {
                View::Status(TaskMarker::Canceled) => 4,
                View::Status(TaskMarker::Doing) => 2,
                View::Status(TaskMarker::Todo) => 1,
                _ => 0,
            }),
            [
                (View::Status(TaskMarker::Todo), 1),
                (View::Status(TaskMarker::Doing), 2),
                (View::Status(TaskMarker::Canceled), 4),
            ]
        );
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
    fn completed_in_view_elsewhere_follows_the_planned_date() {
        let (_graph, tasks) = load(concat!(
            "- DONE overdue\n",
            "  SCHEDULED: <2021-10-21 Thu>\n",
            "- DONE planned today\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
            "- DONE planned later\n",
            "  SCHEDULED: <2026-12-10 Thu>\n",
        ));
        let overdue = task(&tasks, "overdue");
        let planned = task(&tasks, "planned today");
        let later = task(&tasks, "planned later");
        // Outside Today, the completion timestamp is irrelevant and the planned date decides.
        assert!(completed_in_view(View::Overdue, overdue, today(), None));
        assert!(completed_in_view(
            View::Overdue,
            overdue,
            today(),
            Some(local_instant(today(), 12))
        ));
        // Today ignores the planned date: only a completion recorded today counts.
        assert!(completed_in_view(
            View::Today,
            planned,
            today(),
            Some(local_instant(today(), 12))
        ));
        assert!(!completed_in_view(View::Today, planned, today(), None));
        assert!(completed_in_view(View::Upcoming, later, today(), None));
        // A status view matches by status, not by date, so its tasks are never listed by date.
        assert!(!completed_in_view(
            View::Status(TaskMarker::Done),
            planned,
            today(),
            None
        ));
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
            .filter(|task| View::Upcoming.includes(task, today()))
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
            .filter(|task| View::Someday.includes(task, today()))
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
    fn today_puts_working_tasks_before_dated_ones_and_overdue_last() {
        let (_graph, tasks) = load(concat!(
            "- TODO dated today\n",
            "  SCHEDULED: <2026-12-01 Tue>\n",
            "- DOING working\n",
            "- WAIT overdue\n",
            "  DEADLINE: <2026-11-30 Mon>\n",
        ));
        assert_eq!(
            task_group(View::Today, task(&tasks, "working"), today()),
            Group::Working
        );
        assert_eq!(
            task_group(View::Today, task(&tasks, "dated today"), today()),
            Group::Today
        );
        assert_eq!(
            task_group(View::Today, task(&tasks, "overdue"), today()),
            Group::Overdue
        );
        assert!(Group::Working < Group::Today);
        assert!(Group::Today < Group::Overdue);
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
        assert!(View::Status(TaskMarker::Waiting).includes(blocked, today()));
        assert!(View::Status(TaskMarker::Wait).includes(blocked, today()));
        assert!(View::Status(TaskMarker::Canceled).includes(dropped, today()));
        assert!(terminal_view(View::Status(dropped.status)));
        assert!(!terminal_view(View::Status(building.status)));
        assert_eq!(work_status(blocked.status), None);
        assert_eq!(work_status(building.status), None);
    }

    #[test]
    fn find_external_task_tracks_moved_durable_and_ambiguous_tasks() {
        let graph = tempfile::tempdir().unwrap();
        let pages = graph.path().join("pages");
        std::fs::create_dir(&pages).unwrap();
        let page = pages.join("Tasks.md");
        std::fs::write(&page, "- TODO alpha\n- TODO beta\n- TODO gamma\n").unwrap();
        let mut store = TaskStore::open(graph.path()).unwrap();
        let previous = store.list(today(), false).unwrap();
        let alpha = task(&previous, "alpha");
        // Reordering keeps every text unique, so the unique-text fallback finds the task.
        std::fs::write(&page, "- TODO gamma\n- TODO alpha\n- TODO beta\n").unwrap();
        let tasks = store.list(today(), true).unwrap();
        assert_eq!(find_external_task(&tasks, alpha), Some(1));

        // A durable task is found by position even when its text changed.
        std::fs::write(
            &page,
            concat!(
                "- TODO renamed\n",
                "  id:: 61111111-1111-1111-1111-111111111111\n",
                "- TODO other\n",
            ),
        )
        .unwrap();
        let before = store.list(today(), true).unwrap();
        let durable = &before[0];
        assert!(durable.durable());
        std::fs::write(
            &page,
            concat!(
                "- TODO other\n",
                "- DONE renamed\n",
                "  id:: 61111111-1111-1111-1111-111111111111\n",
            ),
        )
        .unwrap();
        let after = store.list(today(), true).unwrap();
        assert_eq!(find_external_task(&after, durable), Some(1));

        // Duplicate text at another position is ambiguous, so nothing is matched.
        std::fs::write(&page, "- TODO x\n- TODO dup\n- TODO dup\n").unwrap();
        let duplicate = store
            .list(today(), true)
            .unwrap()
            .into_iter()
            .enumerate()
            .find(|(index, task)| *index == 1 && task.title == "dup")
            .map(|(_, task)| task)
            .unwrap();
        std::fs::write(&page, "- TODO dup\n- TODO y\n- TODO dup\n").unwrap();
        let tasks = store.list(today(), true).unwrap();
        assert_eq!(find_external_task(&tasks, &duplicate), None);
    }
}
