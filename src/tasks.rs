use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, Local, NaiveDate, NaiveTime, TimeZone as _};
use directories::ProjectDirs;
use logseq_graph::document::{PageDocument, PageFacts};
use logseq_graph::domain::{
    BlockView, JournalDate, PageCommit, PageOperation, PlanningKind, Priority, QueryBlock,
    QueryContext, QueryOutcome, RootedSnapshot, TaskEdit, TaskMarker,
};
use logseq_graph::engine::{Freshness, Graph, OpenOptions};
use sha2::{Digest, Sha256};

pub fn status_group(marker: TaskMarker) -> TaskMarker {
    match marker {
        TaskMarker::Wait => TaskMarker::Waiting,
        TaskMarker::Cancelled => TaskMarker::Canceled,
        _ => marker,
    }
}

fn reopen_marker(root: &Path) -> TaskMarker {
    let Ok(config) = fs::read_to_string(root.join("logseq/config.edn")) else {
        return TaskMarker::Todo;
    };
    if umol_edn::read_string(&config).ok().is_some_and(|config| {
        config
            .get_keyword("preferred-workflow")
            .and_then(|value| value.as_keyword())
            .is_some_and(|workflow| workflow.as_str().eq_ignore_ascii_case("now"))
    }) {
        TaskMarker::Later
    } else {
        TaskMarker::Todo
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Today,
    Overdue,
    Upcoming,
    Anytime,
    Someday,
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
            Self::Status(marker) => status_group(marker).as_str(),
        }
    }

    pub fn includes(self, task: &Task, today: NaiveDate) -> bool {
        self.includes_planning(
            task.status,
            task.date(PlanningKind::Scheduled),
            task.date(PlanningKind::Deadline),
            today,
        )
    }

    fn includes_planning(
        self,
        status: TaskMarker,
        scheduled: Option<NaiveDate>,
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
                        && scheduled.is_none()
                        && deadline.is_none()
                }
                _ => self.matches_dates(scheduled, deadline, today),
            }
    }

    pub fn matches_date(self, task: &Task, today: NaiveDate) -> bool {
        self.matches_dates(
            task.date(PlanningKind::Scheduled),
            task.date(PlanningKind::Deadline),
            today,
        )
    }

    fn matches_dates(
        self,
        scheduled: Option<NaiveDate>,
        deadline: Option<NaiveDate>,
        today: NaiveDate,
    ) -> bool {
        let days = planning_date(scheduled, deadline).map(|date| (date - today).num_days());
        match self {
            Self::Today => {
                days.is_some_and(|days| days <= 0)
                    || deadline.is_some_and(|day| deadline_soon(day, today))
            }
            Self::Overdue => days.is_some_and(|days| days < 0),
            Self::Upcoming => days.is_some_and(|days| (1..=14).contains(&days)),
            Self::Someday => days.is_some_and(|days| days > 14),
            Self::Anytime | Self::Status(_) => false,
        }
    }
}

fn planning_date(scheduled: Option<NaiveDate>, deadline: Option<NaiveDate>) -> Option<NaiveDate> {
    scheduled.into_iter().chain(deadline).min()
}

pub fn deadline_soon(deadline: NaiveDate, today: NaiveDate) -> bool {
    (1..=3).contains(&(deadline - today).num_days())
}

fn active(status: TaskMarker) -> bool {
    !matches!(
        status_group(status),
        TaskMarker::Done | TaskMarker::Canceled
    )
}

fn working(status: TaskMarker) -> bool {
    matches!(status, TaskMarker::Doing | TaskMarker::Now)
}

/// A task's identity, stable across graph refreshes.
///
/// A Logseq block with an `id::` property keeps that id; every other block is identified by a hash
/// of its page, position and text. The value is computed once, when the task is parsed, so `Vec`
/// positions never have to be remapped after a refresh.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TaskId(String);

impl TaskId {
    fn of(block: &QueryBlock) -> Self {
        if let Some(id) = block.selector().durable_id() {
            return Self(format!("id:{id}"));
        }
        let mut hash = Sha256::new();
        hash.update((u64::from(block.preorder()) + 1).to_be_bytes());
        hash.update(block.page().as_bytes());
        hash.update([0]);
        hash.update(block.text().as_bytes());
        Self(format!("block:{:x}", hash.finalize()))
    }
}

impl AsRef<str> for TaskId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for TaskId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone)]
pub struct Task {
    id: TaskId,
    block: QueryBlock,
    journal_date: Option<NaiveDate>,
    ancestors: Vec<String>,
    logbook_time: Option<i64>,
    pub title: String,
    pub status: TaskMarker,
}

impl Task {
    pub fn is_active(&self) -> bool {
        active(self.status)
    }

    pub fn is_working(&self) -> bool {
        working(self.status)
    }

    pub fn priority(&self) -> Option<Priority> {
        self.block.priority()
    }

    pub fn page(&self) -> &str {
        self.block.page()
    }

    pub fn journal_date(&self) -> Option<NaiveDate> {
        self.journal_date
    }

    pub fn ancestors(&self) -> &[String] {
        &self.ancestors
    }

    pub fn block_position(&self) -> u64 {
        u64::from(self.block.preorder()) + 1
    }

    pub fn id(&self) -> &TaskId {
        &self.id
    }

    pub fn activity_key(&self) -> String {
        self.id.0.clone()
    }

    pub fn same_position(&self, other: &Self) -> bool {
        match (
            self.block.selector().durable_id(),
            other.block.selector().durable_id(),
        ) {
            (Some(left), Some(right)) => left == right,
            (None, None) => {
                self.page() == other.page() && self.block_position() == other.block_position()
            }
            _ => false,
        }
    }

    pub fn same_text(&self, other: &Self) -> bool {
        self.block.text() == other.block.text()
    }

    pub fn logbook_time(&self) -> Option<i64> {
        self.logbook_time
    }

    pub fn date(&self, kind: PlanningKind) -> Option<NaiveDate> {
        let day = self.block.planning(kind)?.day();
        NaiveDate::from_ymd_opt((day / 10_000) as i32, (day / 100) % 100, day % 100)
    }

    pub fn planning_date(&self) -> Option<NaiveDate> {
        planning_date(
            self.date(PlanningKind::Scheduled),
            self.date(PlanningKind::Deadline),
        )
    }

    fn from_block(block: QueryBlock) -> Option<Self> {
        let status = block.task_marker()?;
        let logbook_time = (!active(status)
            && block
                .text()
                .lines()
                .any(|line| line.trim().eq_ignore_ascii_case(":LOGBOOK:")))
        .then(|| terminal_logbook_time(block.text()))
        .flatten();
        let (_, title, _) = title_parts(block.text(), status);
        let title = if title.is_empty() {
            "Untitled task"
        } else {
            title
        }
        .to_owned();
        let id = TaskId::of(&block);
        Some(Self {
            id,
            block,
            journal_date: None,
            ancestors: Vec::new(),
            logbook_time,
            title,
            status,
        })
    }

    pub fn title_text(&self) -> &str {
        title_parts(self.block.text(), self.status).1
    }

    pub fn editable_text(&self) -> String {
        editable_parts(self.block.text(), self.status).text()
    }
}

fn parent_titles(task: &Task, blocks: &[BlockView]) -> Vec<String> {
    let by_position = |position| {
        let index = blocks
            .binary_search_by_key(&position, BlockView::preorder)
            .ok()?;
        blocks.get(index)
    };
    let Some(block) = by_position(task.block.preorder())
        .filter(|block| block.selector() == task.block.selector())
    else {
        return Vec::new();
    };
    let mut titles = Vec::new();
    let mut next = block.parent_preorder();
    while let Some(parent) = next.and_then(by_position) {
        let text = parent.text();
        let title = TaskMarker::leading(text).map_or_else(
            || text.lines().next().unwrap_or_default().trim(),
            |marker| title_parts(text, marker).1,
        );
        titles.push(title.to_owned());
        next = parent.parent_preorder();
    }
    titles.reverse();
    titles
}

fn title_parts(text: &str, status: TaskMarker) -> (&str, &str, &str) {
    let end = text.find('\n').unwrap_or(text.len());
    let line = &text[..end];
    let mut title = line[status.as_str().len()..].trim_start();
    if Priority::leading_after(text, Some(status)).is_some() && title.starts_with("[#") {
        title = title[4..].trim_start();
    }
    (
        &line[..line.len() - title.len()],
        title.trim_end(),
        &text[end..],
    )
}

fn editable_facts(text: &str) -> PageFacts {
    let source = format!("- {}\n", text.replace('\n', "\n  "));
    PageFacts::extract(&PageDocument::parse(&source))
}

fn terminal_logbook_time(text: &str) -> Option<i64> {
    fn instant(stamp: &str) -> Option<i64> {
        let mut parts = stamp.split_ascii_whitespace();
        let day = NaiveDate::parse_from_str(parts.next()?, "%Y-%m-%d").ok()?;
        parts.next()?;
        let time = parts.next()?;
        let time = NaiveTime::parse_from_str(time, "%H:%M:%S")
            .or_else(|_| NaiveTime::parse_from_str(time, "%H:%M"))
            .ok()?;
        Some(
            Local
                .from_local_datetime(&day.and_time(time))
                .earliest()?
                .timestamp_micros(),
        )
    }

    let facts = editable_facts(text);
    let block = facts.blocks().first()?;
    block
        .clock_entries()
        .into_iter()
        .filter_map(|clock| clock.end.and_then(instant))
        .max()
        .or_else(|| {
            block
                .completion_stamps()
                .into_iter()
                .filter_map(instant)
                .max()
        })
}

struct EditableParts<'a> {
    prefix: &'a str,
    headline: &'a str,
    planning: &'a str,
    body: &'a str,
    tail: &'a str,
}

impl EditableParts<'_> {
    fn text(&self) -> String {
        if self.body.is_empty() {
            self.headline.to_owned()
        } else {
            format!("{}\n{}", self.headline, self.body)
        }
    }

    fn replace(&self, text: &str) -> String {
        let (headline, body) = text.split_once('\n').unwrap_or((text, ""));
        let separator = if self.prefix.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let body_separator = if body.is_empty() { "" } else { "\n" };
        format!(
            "{}{separator}{headline}{}{body_separator}{body}{}",
            self.prefix, self.planning, self.tail
        )
    }
}

fn editable_parts(text: &str, status: TaskMarker) -> EditableParts<'_> {
    let (prefix, headline, rest) = title_parts(text, status);
    let mut planning_end = 0;
    let mut body_end = 0;
    for line in rest.split_inclusive('\n').skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with([':', '<', '`', '~']) {
            break;
        }
        let probe = editable_facts(&format!("TODO item\n{trimmed}"));
        let [block] = probe.blocks() else { break };
        if !block.properties().is_empty() {
            break;
        }
        let width = 1 + line.trim_end_matches('\n').len();
        if block.timestamps() != Default::default() {
            if body_end != planning_end {
                break;
            }
            planning_end += width;
            body_end = planning_end;
        } else {
            body_end += width;
        }
    }
    EditableParts {
        prefix,
        headline,
        planning: &rest[..planning_end],
        body: rest[planning_end..body_end]
            .strip_prefix('\n')
            .unwrap_or_default()
            .trim_end(),
        tail: &rest[body_end..],
    }
}

pub enum Change {
    Complete,
    Status(TaskMarker),
    Priority(Option<Priority>),
    Planning(PlanningKind, Option<NaiveDate>),
    Title(String),
    Undo(Box<StatusUndo>),
}

#[derive(Debug)]
pub struct StatusUndo {
    before: String,
    after: RootedSnapshot,
}

#[derive(Debug)]
pub enum TaskEditError {
    InvalidTitle,
    Stale,
    Metadata,
}

impl std::fmt::Display for TaskEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidTitle => "Enter non-empty task text.",
            Self::Stale => {
                "This task changed in Logseq. Refresh the graph before editing it again."
            }
            Self::Metadata => {
                "Change priority or dates with the dedicated controls, not in task text."
            }
        })
    }
}

impl std::error::Error for TaskEditError {}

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
        let mut tasks: Vec<_> = blocks
            .iter()
            .cloned()
            .filter_map(Task::from_block)
            .collect();
        if tasks.is_empty() {
            return Ok(tasks);
        }
        let mut reads = self.graph.reads(Freshness::LastScan);
        let journals: HashMap<_, _> = reads
            .pages()?
            .into_value()
            .into_iter()
            .filter_map(|page| Some((page.name().to_owned(), page.journal_date()?)))
            .collect();
        let mut nested = HashMap::<String, Vec<usize>>::new();
        for (index, task) in tasks.iter_mut().enumerate() {
            if let Some(&day) = journals.get(task.page()) {
                task.journal_date =
                    NaiveDate::from_ymd_opt(day.year() as i32, day.month(), day.day());
            }
            if task.block.depth() > 0 {
                nested
                    .entry(task.page().to_owned())
                    .or_default()
                    .push(index);
            }
        }
        for (page, indices) in nested {
            if let Some(blocks) = reads.page_blocks(&page)?.into_value() {
                for index in indices {
                    tasks[index].ancestors = parent_titles(&tasks[index], &blocks);
                }
            }
        }
        Ok(tasks)
    }

    pub fn reload_paths(
        &mut self,
        today: NaiveDate,
        paths: &[PathBuf],
    ) -> Result<Option<Vec<Task>>> {
        let mut paths = paths.to_vec();
        paths.sort_by_key(|path| self.root.join(path).exists());
        match self.graph.refresh_paths(&paths) {
            Ok(report)
                if report.projected() == report.baseline_refreshed() && report.removed() == 0 =>
            {
                Ok(None)
            }
            Ok(_) => self.list(today, false).map(Some),
            Err(_) => self.list(today, true).map(Some),
        }
    }

    pub fn edit(&mut self, task: &Task, change: Change) -> Result<Option<StatusUndo>> {
        let edit = match change {
            Change::Status(status) if status_group(status) == status_group(task.status) => {
                return Ok(None);
            }
            Change::Complete if status_group(task.status) == TaskMarker::Canceled => {
                TaskEdit::SetMarker(reopen_marker(&self.root))
            }
            // An explicit DONE is also a completion, not a raw marker rewrite.
            Change::Complete | Change::Status(TaskMarker::Done) => TaskEdit::ToggleDone {
                reopen_as: if task.status == TaskMarker::Done {
                    reopen_marker(&self.root)
                } else {
                    TaskMarker::Todo
                },
            },
            Change::Status(status) => TaskEdit::SetMarker(status_group(status)),
            Change::Priority(priority) => TaskEdit::SetPriority(priority),
            Change::Planning(kind, day) => TaskEdit::SetPlanningDay {
                kind,
                day: day
                    .map(|day| {
                        JournalDate::new(i64::from(day.year()), day.month(), day.day())
                            .context("Planning date is outside the supported calendar")
                    })
                    .transpose()?,
            },
            Change::Title(title) => return self.edit_title(task, &title).map(|()| None),
            Change::Undo(undo) => {
                self.graph.commit_page(&PageCommit::new(
                    undo.after.page(),
                    undo.after.version().clone(),
                    vec![PageOperation::EditText {
                        block: undo.after.root().child_path().to_vec(),
                        text: undo.before,
                    }],
                ))?;
                return Ok(None);
            }
        };
        let before = if matches!(edit, TaskEdit::SetMarker(_) | TaskEdit::ToggleDone { .. }) {
            self.status_snapshot(task.block.selector(), task.page())
        } else {
            None
        };
        let edited = self
            .graph
            .edit_task(task.block.selector(), edit)?
            .into_value();
        let Some(before) = before else {
            return Ok(None);
        };
        let Some(after) = self.status_snapshot(edited.selector(), edited.page()) else {
            return Ok(None);
        };
        Ok(
            (before.root().text() != after.root().text()).then(|| StatusUndo {
                before: before.root().text().to_owned(),
                after,
            }),
        )
    }

    fn status_snapshot(
        &mut self,
        selector: &logseq_graph::domain::BlockSelector,
        page: &str,
    ) -> Option<RootedSnapshot> {
        let version = self.graph.page_versions(page).ok()?.into_value()?;
        let snapshot = self.graph.block_snapshot(selector).ok()?.into_value()?;
        (snapshot.version() == version.index()).then_some(snapshot)
    }

    fn edit_title(&mut self, task: &Task, title: &str) -> Result<()> {
        let title = title.trim();
        if title == task.editable_text() {
            return Ok(());
        }
        ensure!(
            !title.is_empty() && !title.contains('\r'),
            TaskEditError::InvalidTitle
        );
        let stale = TaskEditError::Stale;
        let current = self
            .graph
            .reads(Freshness::LastScan)
            .block(task.block.selector())?
            .into_value()
            .context(TaskEditError::Stale)?;
        ensure!(current.text() == task.block.text(), stale);
        let versions = self
            .graph
            .page_versions(task.page())?
            .into_value()
            .context(TaskEditError::Stale)?;
        let snapshot = self
            .graph
            .block_snapshot(task.block.selector())?
            .into_value()
            .context(TaskEditError::Stale)?;
        ensure!(snapshot.version() == versions.index(), TaskEditError::Stale);
        let before = snapshot.root().text();
        ensure!(
            TaskMarker::leading(before) == Some(task.status),
            TaskEditError::Stale
        );
        let parts = editable_parts(before, task.status);
        ensure!(parts.text() == task.editable_text(), TaskEditError::Stale);
        let text = parts.replace(title);
        ensure!(
            editable_parts(&text, task.status).text() == title,
            TaskEditError::Metadata
        );
        let old = editable_facts(before);
        let new = editable_facts(&text);
        ensure!(
            old.blocks().len() == new.blocks().len(),
            TaskEditError::Metadata
        );
        let old = old
            .blocks()
            .first()
            .context("Couldn't read the existing task text.")?;
        let new = new
            .blocks()
            .first()
            .context("Couldn't read the edited task text.")?;
        ensure!(
            new.task_marker() == Some(task.status)
                && old.priority() == new.priority()
                && old.timestamps() == new.timestamps(),
            TaskEditError::Metadata
        );
        self.graph.commit_page(&PageCommit::new(
            snapshot.page(),
            snapshot.version().clone(),
            vec![PageOperation::EditText {
                block: snapshot.root().child_path().to_vec(),
                text,
            }],
        ))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn planning_views_apply_early_deadline_and_fourteen_day_boundaries() {
        let today = date(10);
        let views = |scheduled, deadline| {
            View::PLANNING
                .into_iter()
                .filter(|view| view.includes_planning(TaskMarker::Todo, scheduled, deadline, today))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            views(Some(date(9)), Some(date(24))),
            [View::Today, View::Overdue]
        );
        assert_eq!(views(Some(date(10)), None), [View::Today]);
        assert_eq!(views(None, Some(date(10))), [View::Today]);
        assert_eq!(views(Some(date(13)), None), [View::Upcoming]);
        assert_eq!(
            views(Some(date(25)), Some(date(13))),
            [View::Today, View::Upcoming]
        );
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
        for marker in [TaskMarker::Doing, TaskMarker::Now] {
            assert!(View::Today.includes_planning(marker, None, None, today));
            assert!(View::Today.includes_planning(marker, Some(date(25)), None, today));
            assert!(!View::Anytime.includes_planning(marker, None, None, today));
        }
        for marker in [TaskMarker::Todo, TaskMarker::Later] {
            assert!(!View::Today.includes_planning(marker, None, None, today));
            assert!(View::Anytime.includes_planning(marker, None, None, today));
            assert!(!View::Anytime.includes_planning(marker, None, Some(date(25)), today));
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
    fn reports_nested_block_context_and_journal_date() {
        let (_tmp, mut store, _) = fixture();
        let journals = store.root().join("journals");
        fs::create_dir(&journals).unwrap();
        fs::write(
            journals.join("2026_12_01.md"),
            "- Design notes\n  - DOING [#B] Homepage\n    - TODO Share mockups\n",
        )
        .unwrap();
        let tasks = store.list(date(1), true).unwrap();
        let nested = tasks
            .iter()
            .find(|task| task.title == "Share mockups")
            .unwrap();
        assert_eq!(nested.journal_date(), Some(date(1)));
        assert_eq!(nested.ancestors(), ["Design notes", "Homepage"]);
        assert_eq!(nested.block_position(), 3);
        let top = tasks
            .iter()
            .find(|task| task.title == "Send the homepage mockups")
            .unwrap();
        assert_eq!(top.page(), "Studio");
        assert_eq!(top.journal_date(), None);
        assert!(top.ancestors().is_empty());
        assert_eq!(top.block_position(), 1);
    }

    #[test]
    fn reloads_external_edits_renames_and_deletions_but_not_own_writes() {
        let (_tmp, mut store, file) = fixture();
        let today = date(1);
        let original = PathBuf::from("pages/Studio.md");
        let renamed = PathBuf::from("pages/Renamed.md");
        let tasks = store.list(today, false).unwrap();
        store.edit(&tasks[0], Change::Priority(None)).unwrap();
        assert!(
            store
                .reload_paths(today, std::slice::from_ref(&original))
                .unwrap()
                .is_none()
        );
        fs::write(&file, "- TODO External edit\n").unwrap();
        let tasks = store
            .reload_paths(today, std::slice::from_ref(&original))
            .unwrap()
            .unwrap();
        assert_eq!(tasks[0].title, "External edit");
        fs::rename(&file, store.root().join(&renamed)).unwrap();
        let tasks = store
            .reload_paths(today, &[renamed.clone(), original])
            .unwrap()
            .unwrap();
        assert_eq!(tasks[0].page(), "Renamed");
        fs::remove_file(store.root().join(&renamed)).unwrap();
        assert!(
            store
                .reload_paths(today, &[renamed])
                .unwrap()
                .unwrap()
                .is_empty()
        );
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
                "Water the studio plants",
                "Book a room for the design review"
            ]
        );
        assert_eq!(titles(View::Overdue), ["Book a room for the design review"]);
        assert_eq!(titles(View::Upcoming), ["Outline next week's sprint"]);
        assert_eq!(
            titles(View::Status(TaskMarker::Done)),
            ["Set up the shared project board"]
        );
    }

    #[test]
    fn groups_status_spellings_without_rewriting_existing_markers() {
        let (_tmp, mut store, file) = fixture();
        let before = format!(
            "{}- WAITING Waiting too\n- CANCELED Canceled here\n- CANCELLED Also canceled\n",
            fs::read_to_string(&file).unwrap(),
        );
        fs::write(&file, &before).unwrap();
        let tasks = store.list(date(1), true).unwrap();
        for (marker, label, spellings) in [
            (
                TaskMarker::Waiting,
                "WAITING",
                [TaskMarker::Wait, TaskMarker::Waiting],
            ),
            (
                TaskMarker::Canceled,
                "CANCELED",
                [TaskMarker::Canceled, TaskMarker::Cancelled],
            ),
        ] {
            let view = View::Status(marker);
            assert_eq!(view.label(), label);
            let matched = tasks
                .iter()
                .filter(|task| view.includes(task, date(1)))
                .collect::<Vec<_>>();
            assert_eq!(matched.len(), 2);
            for spelling in spellings {
                let task = matched.iter().find(|task| task.status == spelling).unwrap();
                store.edit(task, Change::Status(marker)).unwrap();
            }
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), before);

        let task = tasks
            .iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap();
        store
            .edit(task, Change::Status(TaskMarker::Waiting))
            .unwrap();
        let tasks = store.list(date(1), false).unwrap();
        let task = tasks
            .iter()
            .find(|task| task.title == "Water the studio plants")
            .unwrap();
        assert_eq!(task.status, TaskMarker::Waiting);
        store
            .edit(task, Change::Status(TaskMarker::Canceled))
            .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("TODO [#C] Water", "CANCELED [#C] Water"),
        );
    }

    #[test]
    fn writes_text_and_status_and_reloads_selectors_for_idless_tasks() {
        let (_tmp, mut store, file) = fixture();
        let before = fs::read_to_string(&file).unwrap().replace(
            "DEADLINE: <2026-12-01 Tue 10:00-11:00>",
            "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n  owner:: Studio\n  - Keep this child",
        );
        fs::write(&file, &before).unwrap();
        store.list(date(1), true).unwrap();
        let find = |store: &mut TaskStore| {
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .find(|task| task.title.contains("homepage mockups"))
                .unwrap()
        };
        for change in [
            Change::Status(TaskMarker::Now),
            Change::Title("Share the homepage mockups 文案".into()),
            Change::Status(TaskMarker::Doing),
            Change::Complete,
        ] {
            let task = find(&mut store);
            let updates_details = matches!(&change, Change::Status(TaskMarker::Doing));
            store.edit(&task, change).unwrap();
            if updates_details {
                let updated = find(&mut store);
                assert_eq!(updated.status, TaskMarker::Doing);
                assert_eq!(updated.title, "Share the homepage mockups 文案");
            }
        }
        let content = fs::read_to_string(file).unwrap();
        assert_eq!(find(&mut store).title, "Share the homepage mockups 文案");
        assert_eq!(
            content,
            before.replace(
                "TODO [#A] Send the homepage mockups",
                "DONE [#A] Share the homepage mockups 文案",
            )
        );
    }

    #[test]
    fn writes_multiple_lines_of_text_without_touching_existing_fields() {
        let (_tmp, mut store, file) = fixture();
        let before = fs::read_to_string(&file).unwrap();
        let find = |store: &mut TaskStore| {
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Send the homepage mockups")
                .unwrap()
        };
        let task = find(&mut store);
        store
            .edit(
                &task,
                Change::Title("Send the homepage mockups\nReview the Chinese copy".into()),
            )
            .unwrap();
        assert_eq!(
            find(&mut store).editable_text(),
            "Send the homepage mockups\nReview the Chinese copy"
        );
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            before.replace(
                "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n",
                "DEADLINE: <2026-12-01 Tue 10:00-11:00>\n  Review the Chinese copy\n"
            )
        );
    }

    #[test]
    fn writes_priority_and_planning_days_without_rewriting_the_repeater() {
        let (_tmp, mut store, file) = fixture();
        let find = |store: &mut TaskStore| {
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Water the studio plants")
                .unwrap()
        };
        for change in [
            Change::Priority(Some(Priority::A)),
            Change::Planning(PlanningKind::Scheduled, NaiveDate::from_ymd_opt(2027, 3, 5)),
            Change::Planning(PlanningKind::Deadline, Some(date(6))),
            Change::Planning(PlanningKind::Deadline, None),
        ] {
            let task = find(&mut store);
            store.edit(&task, change).unwrap();
        }
        let after = find(&mut store);
        assert_eq!(after.priority(), Some(Priority::A));
        assert_eq!(after.date(PlanningKind::Deadline), None);
        assert_eq!(
            after.date(PlanningKind::Scheduled),
            NaiveDate::from_ymd_opt(2027, 3, 5)
        );
        assert!(
            fs::read_to_string(file)
                .unwrap()
                .contains("SCHEDULED: <2027-03-05 Fri .+1w>")
        );
    }

    #[test]
    fn clears_priority_without_changing_the_status_or_title() {
        let (_tmp, mut store, file) = fixture();
        let find = |store: &mut TaskStore| {
            store
                .list(date(1), false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == "Send the homepage mockups")
                .unwrap()
        };
        let before = find(&mut store);
        assert_eq!(before.priority(), Some(Priority::A));
        store.edit(&before, Change::Priority(None)).unwrap();
        let after = find(&mut store);
        assert_eq!(after.priority(), None);
        assert_eq!(after.status, before.status);
        assert!(
            fs::read_to_string(file)
                .unwrap()
                .starts_with("- TODO Send the homepage mockups\n")
        );
    }

    #[test]
    fn refuses_to_overwrite_an_external_edit_or_add_priority() {
        let (_tmp, mut store, file) = fixture();
        let task = store
            .list(date(1), false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Book a room for the design review")
            .unwrap();
        let before = fs::read_to_string(&file).unwrap();
        let error = store
            .edit(&task, Change::Title("[#A] Book the main room".into()))
            .unwrap_err();
        assert!(error.to_string().contains("Change priority or dates"));
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
        let external = before.replace("Book a room", "Reserve a room");
        fs::write(&file, &external).unwrap();
        assert!(
            store
                .edit(&task, Change::Title("Book the main room".into()))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), external);
    }

    #[test]
    fn advances_a_repeater_and_undo_restores_the_written_occurrence() {
        let (_tmp, mut store, file) = fixture();
        let before = "- DOING Water the studio plants\n  SCHEDULED: <2026-12-01 Tue +1w>\n";
        fs::write(&file, before).unwrap();
        let task = store.list(date(1), true).unwrap().remove(0);
        let undo = store
            .edit(&task, Change::Status(TaskMarker::Done))
            .unwrap()
            .unwrap();
        let task = store.list(date(1), false).unwrap().remove(0);
        assert_eq!(task.status, TaskMarker::Todo);
        assert_eq!(task.date(PlanningKind::Scheduled), Some(date(8)));
        assert!(
            fs::read_to_string(&file)
                .unwrap()
                .contains("* State \"DONE\" from \"DOING\"")
        );
        store.edit(&task, Change::Undo(Box::new(undo))).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), before);
    }

    #[test]
    fn completing_closes_the_clock_and_unchecking_respects_preferred_workflow() {
        let (_tmp, mut store, file) = fixture();
        let before = "- DOING Review\n  :LOGBOOK:\n  CLOCK: [2000-01-01 Sat 00:00:00]\n  :END:\n";
        fs::write(&file, before).unwrap();
        let task = store.list(date(1), true).unwrap().remove(0);
        store.edit(&task, Change::Complete).unwrap();
        let done = store.list(date(1), false).unwrap().remove(0);
        assert_eq!(done.status, TaskMarker::Done);
        let content = fs::read_to_string(&file).unwrap();
        assert!(content.contains("CLOCK: [2000-01-01 Sat 00:00:00]--["));
        assert!(content.contains("] =>  "));
        assert!(!content.contains("* State"));
        store.edit(&done, Change::Complete).unwrap();
        let todo = store.list(date(1), false).unwrap().remove(0);
        assert_eq!(todo.status, TaskMarker::Todo);
        store.edit(&todo, Change::Complete).unwrap();
        let logseq = store.root().join("logseq");
        fs::create_dir(&logseq).unwrap();
        fs::write(
            logseq.join("config.edn"),
            "{:nested {:preferred-workflow :todo}\n :preferred-workflow :now}",
        )
        .unwrap();
        let done = store.list(date(1), true).unwrap().remove(0);
        store.edit(&done, Change::Complete).unwrap();
        assert_eq!(
            store.list(date(1), false).unwrap()[0].status,
            TaskMarker::Later
        );
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            content.replacen("DONE", "LATER", 1)
        );
    }
}
