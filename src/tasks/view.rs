use chrono::NaiveDate;
use logseq_graph::domain::{PlanningKind, RepeatUnit, TaskMarker};

use super::task::{DateKind, Task};

/// How far the planning views look ahead, in days after today.
///
/// Today's lookahead is at most `due_soon` days, Upcoming takes days `1..=upcoming`, and Someday
/// everything later. The due-soon window never reaches past the Upcoming one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Horizon {
    due_soon: i64,
    upcoming: i64,
}

impl Default for Horizon {
    /// Today looks two days ahead and Upcoming two weeks, which is what the app has always done.
    fn default() -> Self {
        Self::new(2, 14)
    }
}

impl Horizon {
    /// The widest window a setting may name, in days.
    pub const MAX: i64 = 365;

    /// The windows a pair of day counts asks for, held to what they can mean: no window is longer
    /// than [`Horizon::MAX`], none is negative, and due soon is no later than Upcoming.
    pub fn new(due_soon: i64, upcoming: i64) -> Self {
        let upcoming = upcoming.clamp(0, Self::MAX);
        Self {
            due_soon: due_soon.clamp(0, upcoming),
            upcoming,
        }
    }

    /// The days after today that Today shows ahead of its own day.
    pub fn due_soon(self) -> i64 {
        self.due_soon
    }

    /// The days after today that Upcoming covers; later days belong to Someday.
    pub fn upcoming(self) -> i64 {
        self.upcoming
    }

    /// Whether `date` is one of the days Today shows ahead of its own.
    pub fn is_due_soon(self, date: NaiveDate, today: NaiveDate) -> bool {
        (1..=self.due_soon).contains(&(date - today).num_days())
    }
}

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
    Waiting,
    Overdue,
    Upcoming,
    Anytime,
    Someday,
    Completed,
    Calendar,
    Status(TaskMarker),
}

impl View {
    pub const PLAN_ROWS: [Self; 4] = [Self::Today, Self::Upcoming, Self::Anytime, Self::Someday];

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
            Self::Waiting => "Waiting",
            Self::Overdue => "Overdue",
            Self::Upcoming => "Upcoming",
            Self::Anytime => "Anytime",
            Self::Someday => "Someday",
            Self::Completed => "Completed",
            Self::Calendar => "Calendar",
            Self::Status(marker) => status_group(marker).as_str(),
        }
    }

    pub fn includes(self, task: &Task, today: NaiveDate, horizon: Horizon) -> bool {
        if self == Self::Today && repeats_daily_or_faster(task) {
            return active(task.status) && self.matches_date(task, today, horizon);
        }
        self.includes_planning(
            task.status,
            task.effective_date(),
            task.date(PlanningKind::Deadline),
            today,
            horizon,
        )
    }

    fn includes_planning(
        self,
        status: TaskMarker,
        effective_date: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
        today: NaiveDate,
        horizon: Horizon,
    ) -> bool {
        if let Self::Status(marker) = self {
            return status_group(marker) == status_group(status);
        }
        if self == Self::Waiting {
            return status_group(status) == TaskMarker::Waiting;
        }
        if self == Self::Completed {
            return !active(status);
        }
        active(status)
            && match self {
                Self::Today if working(status) => true,
                Self::Anytime => {
                    matches!(
                        status_group(status),
                        TaskMarker::Todo | TaskMarker::Later | TaskMarker::Waiting
                    ) && effective_date.is_none()
                }
                _ => self.matches_dates(effective_date, deadline, today, horizon),
            }
    }

    pub fn matches_date(self, task: &Task, today: NaiveDate, horizon: Horizon) -> bool {
        self.matching_date(task, today, horizon).is_some()
    }

    /// The day that matches this view's date filter, independently of task status.
    pub fn matching_date(
        self,
        task: &Task,
        today: NaiveDate,
        horizon: Horizon,
    ) -> Option<(NaiveDate, DateKind)> {
        task.effective_date_with_kind()
            .filter(|(date, _)| {
                self.matches_day(*date, today, horizon)
                    && (self != Self::Today || *date <= today || !repeats_daily_or_faster(task))
            })
            .or_else(|| {
                self.matches_todays_deadline(task.date(PlanningKind::Deadline), today)
                    .then_some((today, DateKind::Deadline))
            })
    }

    fn matches_dates(
        self,
        effective_date: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
        today: NaiveDate,
        horizon: Horizon,
    ) -> bool {
        effective_date.is_some_and(|date| self.matches_day(date, today, horizon))
            || self.matches_todays_deadline(deadline, today)
    }

    fn matches_todays_deadline(self, deadline: Option<NaiveDate>, today: NaiveDate) -> bool {
        self == Self::Today && deadline == Some(today)
    }

    fn matches_day(self, date: NaiveDate, today: NaiveDate, horizon: Horizon) -> bool {
        let days = (date - today).num_days();
        match self {
            // Today holds the day's own work, overdue work and whatever is just ahead.
            Self::Today => days <= horizon.due_soon(),
            Self::Overdue => days < 0,
            Self::Upcoming => (1..=horizon.upcoming()).contains(&days),
            Self::Someday => days > horizon.upcoming(),
            Self::Waiting | Self::Anytime | Self::Completed | Self::Calendar | Self::Status(_) => {
                false
            }
        }
    }
}

fn repeats_daily_or_faster(task: &Task) -> bool {
    [PlanningKind::Scheduled, PlanningKind::Deadline]
        .into_iter()
        .filter_map(|kind| task.planned(kind)?.repeat)
        .any(|repeat| match repeat.every.unit {
            RepeatUnit::Hour => repeat.every.count <= 24,
            RepeatUnit::Day => repeat.every.count == 1,
            RepeatUnit::Week | RepeatUnit::Month | RepeatUnit::Year => false,
        })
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
    use chrono::Days;

    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn days_after(day: NaiveDate, days: u64) -> NaiveDate {
        day.checked_add_days(Days::new(days)).unwrap()
    }

    /// The planning views `scheduled`/`deadline` put a task in.
    fn views(
        horizon: Horizon,
        scheduled: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
    ) -> Vec<View> {
        let today = date(10);
        let effective_date = scheduled.into_iter().chain(deadline).min();
        View::PLANNING
            .into_iter()
            .filter(|view| {
                view.includes_planning(TaskMarker::Todo, effective_date, deadline, today, horizon)
            })
            .collect()
    }

    #[test]
    fn the_default_horizon_is_the_apps_own() {
        assert_eq!(Horizon::default(), Horizon::new(2, 14));
        assert_eq!(Horizon::default().due_soon(), 2);
        assert_eq!(Horizon::default().upcoming(), 14);
    }

    #[test]
    fn a_horizon_is_held_to_what_its_two_windows_can_mean() {
        // Due soon cannot outrun Upcoming, or a day would be in Today and in Someday at once.
        assert_eq!(Horizon::new(30, 14).due_soon(), 14);
        assert_eq!(Horizon::new(30, 14).upcoming(), 14);
        assert_eq!(Horizon::new(-5, 14), Horizon::new(0, 14));
        assert_eq!(Horizon::new(2, -1), Horizon::new(0, 0));
        assert_eq!(Horizon::new(2, 10_000).upcoming(), Horizon::MAX);
        assert_eq!(Horizon::new(10_000, 10_000).due_soon(), Horizon::MAX);
    }

    #[test]
    fn planning_views_apply_the_default_boundaries() {
        let horizon = Horizon::default();
        // Anything older than today is overdue, even with a deadline still ahead.
        assert_eq!(
            views(horizon, Some(date(9)), Some(date(24))),
            [View::Today, View::Overdue]
        );
        // A task due today stays in Today however long it has been in the list.
        assert_eq!(
            views(horizon, Some(date(9)), Some(date(10))),
            [View::Today, View::Overdue]
        );
        assert_eq!(views(horizon, Some(date(10)), None), [View::Today]);
        assert_eq!(views(horizon, None, Some(date(10))), [View::Today]);
        assert_eq!(
            views(horizon, Some(date(11)), None),
            [View::Today, View::Upcoming]
        );
        assert_eq!(
            views(horizon, Some(date(25)), Some(date(12))),
            [View::Today, View::Upcoming]
        );
        assert_eq!(views(horizon, Some(date(13)), None), [View::Upcoming]);
        // A deadline three days out is upcoming, not today.
        assert_eq!(
            views(horizon, Some(date(25)), Some(date(13))),
            [View::Upcoming]
        );
        assert_eq!(views(horizon, None, Some(date(14))), [View::Upcoming]);
        assert_eq!(
            views(horizon, Some(date(24)), Some(date(25))),
            [View::Upcoming]
        );
        assert_eq!(views(horizon, None, Some(date(25))), [View::Someday]);
        assert_eq!(views(horizon, Some(date(25)), None), [View::Someday]);
    }

    #[test]
    fn wider_windows_move_the_boundaries_with_them() {
        let today = date(10);
        let horizon = Horizon::new(5, 30);
        assert_eq!(
            views(horizon, Some(days_after(today, 5)), None),
            [View::Today, View::Upcoming]
        );
        assert_eq!(
            views(horizon, Some(days_after(today, 6)), None),
            [View::Upcoming]
        );
        assert_eq!(
            views(horizon, Some(days_after(today, 30)), None),
            [View::Upcoming]
        );
        assert_eq!(
            views(horizon, Some(days_after(today, 31)), None),
            [View::Someday]
        );
        // Today's own day is still Today whatever the window.
        assert_eq!(views(horizon, Some(today), None), [View::Today]);

        // A window of zero days leaves Today its own day and Someday everything after today.
        let narrow = Horizon::new(0, 0);
        assert_eq!(
            views(narrow, Some(days_after(today, 1)), None),
            [View::Someday]
        );
        assert_eq!(views(narrow, Some(today), None), [View::Today]);
    }

    #[test]
    fn undated_waiting_tasks_are_in_anytime_and_dated_ones_stay_in_date_views() {
        let today = date(10);
        let horizon = Horizon::default();
        for marker in [TaskMarker::Waiting, TaskMarker::Wait] {
            let planning_views = |day| {
                View::PLANNING
                    .into_iter()
                    .filter(|view| view.includes_planning(marker, day, day, today, horizon))
                    .collect::<Vec<_>>()
            };
            assert_eq!(planning_views(None), [View::Anytime]);
            assert_eq!(planning_views(Some(date(13))), [View::Upcoming]);
        }
    }

    #[test]
    fn working_tasks_are_always_today_and_undated_todos_are_anytime() {
        let today = date(10);
        let horizon = Horizon::default();
        for marker in [TaskMarker::Doing, TaskMarker::Now, TaskMarker::InProgress] {
            assert!(View::Today.includes_planning(marker, None, None, today, horizon));
            assert!(View::Today.includes_planning(marker, Some(date(25)), None, today, horizon));
            assert!(View::Today.includes_planning(marker, Some(date(9)), None, today, horizon));
            assert!(!View::Anytime.includes_planning(marker, None, None, today, horizon));
        }
        for marker in [TaskMarker::Todo, TaskMarker::Later] {
            assert!(!View::Today.includes_planning(marker, None, None, today, horizon));
            assert!(View::Anytime.includes_planning(marker, None, None, today, horizon));
            assert!(!View::Anytime.includes_planning(
                marker,
                Some(date(25)),
                Some(date(25)),
                today,
                horizon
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
                        .all(|view| !view.includes_planning(marker, day, day, today, horizon))
                );
            }
            assert!(View::Status(marker).includes_planning(marker, None, None, today, horizon));
        }
    }
}
