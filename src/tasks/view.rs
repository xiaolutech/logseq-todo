use chrono::NaiveDate;
use logseq_graph::domain::{PlanningKind, TaskMarker};

use super::task::Task;

const DUE_SOON_DAYS: i64 = 2;

/// Collapse the marker spellings that Logseq treats as one status.
pub fn status_group(marker: TaskMarker) -> TaskMarker {
    match marker {
        TaskMarker::Wait => TaskMarker::Waiting,
        TaskMarker::Cancelled => TaskMarker::Canceled,
        _ => marker,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Today,
    Overdue,
    Upcoming,
    Anytime,
    Someday,
    Calendar,
    Status(TaskMarker),
}

impl View {
    pub const PLANNING: [Self; 5] = [
        Self::Today,
        Self::Overdue,
        Self::Upcoming,
        Self::Anytime,
        Self::Someday,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Overdue => "Overdue",
            Self::Upcoming => "Upcoming",
            Self::Anytime => "Anytime",
            Self::Someday => "Someday",
            Self::Calendar => "Calendar",
            Self::Status(marker) => status_group(marker).as_str(),
        }
    }

    pub fn includes(self, task: &Task, today: NaiveDate) -> bool {
        self.includes_planning(
            task.status,
            task.effective_date(),
            task.date(PlanningKind::Deadline),
            today,
        )
    }

    fn includes_planning(
        self,
        status: TaskMarker,
        effective_date: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
        today: NaiveDate,
    ) -> bool {
        if let Self::Status(marker) = self {
            return status_group(marker) == status_group(status);
        }
        active(status)
            && match self {
                Self::Today if working(status) => true,
                Self::Anytime => {
                    matches!(status, TaskMarker::Todo | TaskMarker::Later)
                        && effective_date.is_none()
                }
                _ => self.matches_dates(effective_date, deadline, today),
            }
    }

    pub fn matches_date(self, task: &Task, today: NaiveDate) -> bool {
        self.matches_dates(
            task.effective_date(),
            task.date(PlanningKind::Deadline),
            today,
        )
    }

    fn matches_dates(
        self,
        effective_date: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
        today: NaiveDate,
    ) -> bool {
        let days = effective_date.map(|date| (date - today).num_days());
        match self {
            Self::Today => {
                days.is_some_and(|days| days <= DUE_SOON_DAYS) || deadline == Some(today)
            }
            Self::Overdue => days.is_some_and(|days| days < 0),
            Self::Upcoming => days.is_some_and(|days| (1..=14).contains(&days)),
            Self::Someday => days.is_some_and(|days| days > 14),
            Self::Anytime | Self::Calendar | Self::Status(_) => false,
        }
    }
}

pub fn due_soon(date: NaiveDate, today: NaiveDate) -> bool {
    (1..=DUE_SOON_DAYS).contains(&(date - today).num_days())
}

pub fn deadline_soon(deadline: NaiveDate, today: NaiveDate) -> bool {
    (1..=3).contains(&(deadline - today).num_days())
}

pub(super) fn active(status: TaskMarker) -> bool {
    !matches!(
        status_group(status),
        TaskMarker::Done | TaskMarker::Canceled
    )
}

pub(super) fn working(status: TaskMarker) -> bool {
    matches!(
        status,
        TaskMarker::Doing | TaskMarker::Now | TaskMarker::InProgress
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn planning_views_apply_the_today_deadline_and_fourteen_day_boundaries() {
        let today = date(10);
        let views = |scheduled: Option<NaiveDate>, deadline| {
            let effective_date = scheduled.into_iter().chain(deadline).min();
            View::PLANNING
                .into_iter()
                .filter(|view| {
                    view.includes_planning(TaskMarker::Todo, effective_date, deadline, today)
                })
                .collect::<Vec<_>>()
        };
        // Anything older than today is overdue, even with a deadline still ahead.
        assert_eq!(
            views(Some(date(9)), Some(date(24))),
            [View::Today, View::Overdue]
        );
        // A task due today stays in Today however long it has been in the list.
        assert_eq!(
            views(Some(date(9)), Some(date(10))),
            [View::Today, View::Overdue]
        );
        assert_eq!(views(Some(date(10)), None), [View::Today]);
        assert_eq!(views(None, Some(date(10))), [View::Today]);
        assert_eq!(views(Some(date(11)), None), [View::Today, View::Upcoming]);
        assert_eq!(
            views(Some(date(25)), Some(date(12))),
            [View::Today, View::Upcoming]
        );
        assert_eq!(views(Some(date(13)), None), [View::Upcoming]);
        // A deadline three days out is upcoming, not today.
        assert_eq!(views(Some(date(25)), Some(date(13))), [View::Upcoming]);
        assert_eq!(views(None, Some(date(14))), [View::Upcoming]);
        assert_eq!(views(Some(date(24)), Some(date(25))), [View::Upcoming]);
        assert_eq!(views(None, Some(date(25))), [View::Someday]);
        assert_eq!(views(Some(date(25)), None), [View::Someday]);
        assert!(deadline_soon(date(13), today));
        assert!(!deadline_soon(date(14), today));
        assert!(!deadline_soon(today, today));
    }

    #[test]
    fn working_tasks_are_always_today_and_undated_todos_are_anytime() {
        let today = date(10);
        for marker in [TaskMarker::Doing, TaskMarker::Now, TaskMarker::InProgress] {
            assert!(View::Today.includes_planning(marker, None, None, today));
            assert!(View::Today.includes_planning(marker, Some(date(25)), None, today));
            assert!(View::Today.includes_planning(marker, Some(date(9)), None, today));
            assert!(!View::Anytime.includes_planning(marker, None, None, today));
        }
        for marker in [TaskMarker::Todo, TaskMarker::Later] {
            assert!(!View::Today.includes_planning(marker, None, None, today));
            assert!(View::Anytime.includes_planning(marker, None, None, today));
            assert!(!View::Anytime.includes_planning(
                marker,
                Some(date(25)),
                Some(date(25)),
                today
            ));
        }
        for marker in [
            TaskMarker::Done,
            TaskMarker::Canceled,
            TaskMarker::Cancelled,
        ] {
            for day in [
                None,
                Some(date(9)),
                Some(date(10)),
                Some(date(24)),
                Some(date(25)),
            ] {
                assert!(
                    View::PLANNING
                        .into_iter()
                        .all(|view| !view.includes_planning(marker, day, day, today))
                );
            }
            assert!(View::Status(marker).includes_planning(marker, None, None, today));
        }
    }
}
