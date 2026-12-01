use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, NaiveDate};
use directories::ProjectDirs;
use logseq_graph::document::EditError;
use logseq_graph::domain::{
    JournalDate, PlanningKind, Priority, QueryBlock, QueryContext, QueryOutcome, TaskEdit,
    TaskMarker,
};
use logseq_graph::engine::{Freshness, Graph, OpenOptions, WriteError};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Today,
    Overdue,
    Upcoming,
    Status(TaskMarker),
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Overdue => "Overdue",
            Self::Upcoming => "Upcoming",
            Self::Status(marker) => marker.as_str(),
        }
    }

    pub fn includes(self, task: &Task, today: NaiveDate) -> bool {
        if let Self::Status(marker) = self {
            return marker == task.status;
        }
        if !task.is_active() {
            return false;
        }
        let dates = task.dates();
        match self {
            Self::Today => dates.into_iter().any(|date| date == today),
            Self::Overdue => dates.into_iter().any(|date| date < today),
            Self::Upcoming => dates.into_iter().any(|date| date > today),
            Self::Status(_) => unreachable!(),
        }
    }
}

#[derive(Clone)]
pub struct Task {
    block: QueryBlock,
    pub title: String,
    pub status: TaskMarker,
}

impl Task {
    pub fn is_active(&self) -> bool {
        !matches!(
            self.status,
            TaskMarker::Done | TaskMarker::Canceled | TaskMarker::Cancelled
        )
    }

    pub fn priority(&self) -> Option<Priority> {
        self.block.priority()
    }

    pub fn page(&self) -> &str {
        self.block.page()
    }

    pub fn date(&self, kind: PlanningKind) -> Option<NaiveDate> {
        let day = self.block.planning(kind)?.day();
        NaiveDate::from_ymd_opt((day / 10_000) as i32, (day / 100) % 100, day % 100)
    }

    fn dates(&self) -> impl Iterator<Item = NaiveDate> {
        [PlanningKind::Scheduled, PlanningKind::Deadline]
            .into_iter()
            .filter_map(|kind| self.date(kind))
    }

    fn from_block(block: QueryBlock) -> Option<Self> {
        let status = block.task_marker()?;
        let mut body = block.text()[status.as_str().len()..].trim_start();
        if block.priority().is_some() {
            body = body[4..].trim_start();
        }
        let title = body.lines().next().unwrap_or_default().trim();
        let title = if title.is_empty() {
            "Untitled task"
        } else {
            title
        }
        .to_owned();
        Some(Self {
            block,
            title,
            status,
        })
    }

    fn planning_literal(&self, kind: PlanningKind, day: NaiveDate) -> Result<String> {
        let updated = day.format("%Y-%m-%d %a");
        let Some(old) = self.date(kind) else {
            return Ok(format!("<{updated}>"));
        };

        let label = match kind {
            PlanningKind::Scheduled => "SCHEDULED:",
            PlanningKind::Deadline => "DEADLINE:",
        };
        let old_day = old.format("%Y-%m-%d").to_string();
        let text = self.block.text();
        let upper = text.to_ascii_uppercase();
        let mut matches = upper.match_indices(label).filter_map(|(index, _)| {
            let literal = text[index + label.len()..].trim_start();
            let (open, close) = match literal.as_bytes().first()? {
                b'<' => ('<', '>'),
                b'[' => ('[', ']'),
                _ => return None,
            };
            let body = literal[1..].split_once(close)?.0;
            let remaining = body.trim_start().strip_prefix(&old_day)?;
            let rest = remaining.strip_prefix(char::is_whitespace)?.trim_start();
            let weekday = rest.split_ascii_whitespace().next()?;
            Some((open, &rest[weekday.len()..], close))
        });
        let Some((open, suffix, close)) = matches.next() else {
            anyhow::bail!("Couldn't find the existing planning timestamp safely.");
        };
        ensure!(
            matches.next().is_none(),
            "Multiple matching planning timestamps; edit this date in Logseq."
        );
        Ok(format!("{open}{updated}{suffix}{close}"))
    }
}

#[derive(Clone, Copy)]
pub enum Change {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
    Date(PlanningKind, NaiveDate),
}

pub struct TaskStore {
    graph: Graph,
    root: PathBuf,
}

impl TaskStore {
    pub fn open(path: &Path) -> Result<Self> {
        let root = path
            .canonicalize()
            .with_context(|| format!("Cannot open {}", path.display()))?;
        let dirs = ProjectDirs::from("com", "Xiaolutech", "Logseq Todo")
            .context("Could not locate the app's cache directory")?;
        let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
        Self::open_index(root, &dirs.cache_dir().join(format!("{key:x}.sqlite")))
    }

    fn open_index(root: PathBuf, index: &Path) -> Result<Self> {
        let graph = Graph::open(OpenOptions::new(&root, index))?;
        Ok(Self { graph, root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&mut self, today: NaiveDate, refresh: bool) -> Result<Vec<Task>> {
        let day = JournalDate::new(i64::from(today.year()), today.month(), today.day())
            .context("Date is outside the Logseq calendar")?;
        let query = format!(
            "(task {})",
            TaskMarker::ALL.map(TaskMarker::as_str).join(" ")
        );
        let freshness = if refresh {
            Freshness::CheckNow
        } else {
            Freshness::LastScan
        };
        let answer = self
            .graph
            .reads(freshness)
            .query(&query, &QueryContext::new(day, u32::MAX))?
            .into_value();
        let QueryOutcome::Blocks(blocks) = answer.outcome() else {
            anyhow::bail!("Task query did not return blocks");
        };
        Ok(blocks
            .iter()
            .cloned()
            .filter_map(Task::from_block)
            .collect())
    }

    pub fn edit(&mut self, task: &Task, change: Change) -> Result<()> {
        let timestamp;
        let edit = match change {
            Change::Status(status) if status == task.status => return Ok(()),
            Change::Complete | Change::Status(TaskMarker::Done) => TaskEdit::ToggleDone {
                reopen_as: TaskMarker::Todo,
            },
            Change::Status(status) => TaskEdit::SetMarker(status),
            Change::Priority(priority) => TaskEdit::SetPriority(priority),
            Change::Date(kind, day) => {
                timestamp = task.planning_literal(kind, day)?;
                TaskEdit::SetPlanning {
                    kind,
                    timestamp: &timestamp,
                }
            }
        };
        match self.graph.edit_task(task.block.selector(), edit) {
            Ok(_) => Ok(()),
            Err(WriteError::Edit(EditError::RepeatingTask)) => {
                anyhow::bail!(
                    "This version can't complete repeating tasks yet. No changes were made."
                )
            }
            Err(err) => Err(err.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn fixture() -> (tempfile::TempDir, TaskStore, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
        let file = pages.join("Studio.md");
        fs::write(&file, include_str!("../fixtures/demo/pages/Studio.md")).unwrap();
        let store = TaskStore::open_index(root, &tmp.path().join("index.sqlite")).unwrap();
        (tmp, store, file)
    }

    #[test]
    fn classifies_dates_and_keeps_terminal_tasks_in_status_views() {
        let (_tmp, mut store, _) = fixture();
        let tasks = store.list(date(1), false).unwrap();
        let titles = |view: View| {
            tasks
                .iter()
                .filter(|task| view.includes(task, date(1)))
                .map(|task| task.title.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(View::Today),
            [
                "Send the homepage mockups",
                "Review the onboarding copy",
                "Water the studio plants"
            ]
        );
        assert_eq!(titles(View::Overdue), ["Book a room for the design review"]);
        assert_eq!(
            titles(View::Upcoming),
            ["Review the onboarding copy", "Outline next week's sprint"]
        );
        assert_eq!(
            titles(View::Status(TaskMarker::Done)),
            ["Set up the shared project board"]
        );
    }

    #[test]
    fn writes_metadata_and_reloads_selectors_for_idless_tasks() {
        let (_tmp, mut store, file) = fixture();
        let find = |store: &mut TaskStore| {
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Send the homepage mockups")
                .unwrap()
        };
        for change in [
            Change::Priority(Some(Priority::C)),
            Change::Status(TaskMarker::Now),
            Change::Date(PlanningKind::Scheduled, date(6)),
            Change::Date(PlanningKind::Deadline, date(7)),
            Change::Complete,
        ] {
            let task = find(&mut store);
            store.edit(&task, change).unwrap();
        }
        let content = fs::read_to_string(file).unwrap();
        assert!(content.contains("DONE [#C] Send the homepage mockups"));
        assert!(content.contains("SCHEDULED: <2026-12-06 Sun>"));
        assert!(content.contains("DEADLINE: <2026-12-07 Mon 10:00-11:00>"));
    }

    #[test]
    fn rejects_repeating_completion_without_altering_the_file() {
        let (_tmp, mut store, file) = fixture();
        let task = store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap();
        let before = fs::read_to_string(&file).unwrap();
        for change in [Change::Complete, Change::Status(TaskMarker::Done)] {
            let error = store.edit(&task, change).unwrap_err();
            assert!(error.to_string().contains("repeating tasks"));
            assert_eq!(fs::read_to_string(&file).unwrap(), before);
        }
    }
}
