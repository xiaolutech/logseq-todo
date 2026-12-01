use std::sync::Arc;

use chrono::{Local, NaiveDate, NaiveTime, TimeZone as _};
use logseq_graph::document::{PageDocument, PageFacts};
use logseq_graph::domain::{BlockView, PlanningKind, Priority, QueryBlock, TaskMarker};
use sha2::{Digest, Sha256};

use super::view::{active, planning_date, working};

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
        Self(format!("block:{}", hex::encode(hash.finalize())))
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
    pub(super) block: QueryBlock,
    pub(super) journal_date: Option<NaiveDate>,
    pub(super) ancestors: Arc<[String]>,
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

    pub(super) fn from_block(block: QueryBlock) -> Option<Self> {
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
            ancestors: Arc::default(),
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

pub(super) fn parent_titles(task: &Task, blocks: &[BlockView]) -> Vec<String> {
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

pub(super) fn editable_facts(text: &str) -> PageFacts {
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

pub(super) struct EditableParts<'a> {
    prefix: &'a str,
    headline: &'a str,
    planning: &'a str,
    body: &'a str,
    tail: &'a str,
}

impl EditableParts<'_> {
    pub(super) fn text(&self) -> String {
        if self.body.is_empty() {
            self.headline.to_owned()
        } else {
            format!("{}\n{}", self.headline, self.body)
        }
    }

    pub(super) fn replace(&self, text: &str) -> String {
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

pub(super) fn editable_parts(text: &str, status: TaskMarker) -> EditableParts<'_> {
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
