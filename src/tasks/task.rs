use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone as _};
use logseq_graph::document::{
    ContentSection, DirectiveBlock, DirectiveKind, PageDocument, PageFacts, content_sections,
};
use logseq_graph::domain::{
    BlockId, BlockSelector, Cadence, MatchFacts, PlanningKind, Priority, QueryBlock, RepeatUnit,
    TaskMarker, page_name_key,
};
use sha2::{Digest, Sha256};

use super::view::{active, working};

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
            return Self::durable(id);
        }
        let mut hash = Sha256::new();
        hash.update((u64::from(block.preorder()) + 1).to_be_bytes());
        hash.update(block.page().as_bytes());
        hash.update([0]);
        hash.update(block.text().as_bytes());
        Self(format!("block:{}", hex::encode(hash.finalize())))
    }

    pub(super) fn durable(id: &BlockId) -> Self {
        Self(format!("id:{id}"))
    }

    /// Rebuild an id from its stored spelling, e.g. after an MCP write assigned a durable id.
    pub fn from_stored(value: impl Into<String>) -> Self {
        Self(value.into())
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
    pub(super) fold: BlockFold,
    pub(super) block: QueryBlock,
    pub(super) journal_date: Option<NaiveDate>,
    pub(super) ancestors: Arc<[String]>,
    pub(super) ancestor_tasks: Arc<[Option<TaskId>]>,
    pub(super) page_version: Option<logseq_graph::domain::PageVersion>,
    pub(super) children: Arc<[ChildBullet]>,
    pub(super) outline: Arc<[OutlineEntry]>,
    directives: String,
    logbook_time: Option<i64>,
    tags: Arc<[Tag]>,
    page_refs: Arc<[String]>,
    block_refs: Arc<[String]>,
    pub title: String,
    pub status: TaskMarker,
}

/// A block's graph-backed fold state and conflict-checked write target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockFold {
    pub(super) selector: BlockSelector,
    pub(super) collapsed: bool,
}

impl BlockFold {
    pub(super) fn new(selector: BlockSelector, collapsed: bool) -> Self {
        Self {
            selector,
            collapsed,
        }
    }

    pub fn collapsed(&self) -> bool {
        self.collapsed
    }
}

/// One bullet nested under a task, as the task list previews it.
///
/// `level` is the nesting depth relative to the task's own block: a direct child is `1`, its child
/// is `2`. Nested task blocks are not included here: which of them the list draws as a row of its
/// own depends on the view, so the list composes its preview from [`OutlineEntry`] instead
/// (ADR-0018).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChildBullet {
    pub(super) text: String,
    pub(super) level: u32,
}

impl ChildBullet {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn level(&self) -> u32 {
        self.level
    }
}

/// A source-ordered child block. Nested tasks keep their identity and own their own children.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutlineEntry {
    pub(super) bullet: ChildBullet,
    pub(super) task: Option<TaskId>,
    pub(super) fold: BlockFold,
    pub(super) position: u64,
    pub(super) source: String,
    pub(super) has_children: bool,
}

impl OutlineEntry {
    pub fn block_position(&self) -> u64 {
        self.position
    }

    pub fn fold(&self) -> &BlockFold {
        &self.fold
    }

    pub fn bullet(&self) -> &ChildBullet {
        &self.bullet
    }

    pub fn task(&self) -> Option<&TaskId> {
        self.task.as_ref()
    }

    /// The block's own editable text, without property lines.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the block has children on disk, including ones the outline does not show.
    pub fn has_children(&self) -> bool {
        self.has_children
    }
}

#[derive(Clone, Debug)]
pub struct Tag {
    pub name: String,
    pub key: String,
}

#[derive(Default)]
pub struct TaskSearch(Vec<String>);

impl TaskSearch {
    pub fn new(query: &str) -> Self {
        Self(query.split_whitespace().map(str::to_lowercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, task: &Task) -> bool {
        if self.is_empty() {
            return true;
        }
        let title = task.title_text().to_lowercase();
        let page = task.page().to_lowercase();
        self.0.iter().all(|term| {
            let tag_term = term.strip_prefix('#').unwrap_or(term);
            title.contains(term)
                || page.contains(term)
                || (!tag_term.is_empty()
                    && task.tags().iter().any(|tag| tag.key.contains(tag_term)))
        })
    }
}

/// Which of a task's days a date entry stands for.
///
/// The variants are in the order the calendar stacks them inside one day: the deadline it is due
/// by, the day it is planned for, then the journal day it was written on.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DateKind {
    Deadline,
    Scheduled,
    Written,
}

/// A planning date with the local start time and repetition the block wrote.
///
/// Logseq keeps the time of a planning stamp; the task list used to discard it. The time is
/// optional because most stamps are date-only, and the repetition is optional because most tasks
/// happen once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Planned {
    pub day: NaiveDate,
    pub time: Option<(u8, u8)>,
    pub repeat: Option<Repeat>,
}

/// A planning stamp's repetition, as the block wrote it.
///
/// The spelling is parsed once, when the task is read, so a caller compares parts (how often, by
/// which unit) instead of the string. [`Repeat::spelling`] writes it back in the canonical form
/// Logseq accepts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Repeat {
    pub every: RepeatEvery,
    pub cadence: Cadence,
}

/// How often a repeating task comes back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RepeatEvery {
    pub count: u32,
    pub unit: RepeatUnit,
}

impl Repeat {
    pub fn new(cadence: Cadence, count: u32, unit: RepeatUnit) -> Self {
        Self {
            every: RepeatEvery { count, unit },
            cadence,
        }
    }

    /// The canonical spelling Logseq writes: the cadence prefix, the count and the unit.
    pub fn spelling(self) -> String {
        format!(
            "{}{}{}",
            self.cadence.as_str(),
            self.every.count,
            self.every.unit.as_str()
        )
    }
}

impl DateKind {
    /// How strongly this kind claims a day when two of them fall on the same one.
    fn precedence(self) -> u8 {
        match self {
            Self::Written => 0,
            Self::Scheduled => 1,
            Self::Deadline => 2,
        }
    }
}

impl Task {
    pub fn fold(&self) -> &BlockFold {
        &self.fold
    }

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

    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    pub fn journal_date(&self) -> Option<NaiveDate> {
        self.journal_date
    }

    pub fn ancestors(&self) -> &[String] {
        &self.ancestors
    }

    /// The task each of [`Self::ancestors`] is, when it is one.
    pub fn ancestor_tasks(&self) -> &[Option<TaskId>] {
        &self.ancestor_tasks
    }

    /// The nested bullets shown under this task, in page order and up to the deepest level.
    pub fn children(&self) -> &[ChildBullet] {
        &self.children
    }

    pub fn outline(&self) -> &[OutlineEntry] {
        &self.outline
    }

    pub fn block_position(&self) -> u64 {
        u64::from(self.block.preorder()) + 1
    }

    pub fn id(&self) -> &TaskId {
        &self.id
    }

    /// An opaque graph reference: idless references expire instead of aliasing shifted blocks.
    pub fn reference_id(&self) -> String {
        match self.block.selector() {
            BlockSelector::Durable(_) => self.id.to_string(),
            BlockSelector::Ephemeral(id) => format!("ephemeral:{id}"),
        }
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

    /// A planning date with the local start time the block wrote, if any.
    pub fn planned(&self, kind: PlanningKind) -> Option<Planned> {
        let stamp = self.block.planning(kind)?;
        let day = stamp.day();
        Some(Planned {
            day: NaiveDate::from_ymd_opt((day / 10_000) as i32, (day / 100) % 100, day % 100)?,
            time: stamp.time(),
            // `rhythm` rather than `repetition`: a token that also warns ahead (`+1m/3d`) is
            // still a repeater, and reading it as "none" would put a write on the other field.
            repeat: stamp.rhythm().map(|repetition| Repeat {
                every: RepeatEvery {
                    count: repetition.count(),
                    unit: repetition.unit(),
                },
                cadence: repetition.cadence(),
            }),
        })
    }

    /// The repeater token as the block wrote it, including any `/…` warning suffix.
    ///
    /// The parts above drop that suffix on purpose, so a caller that shows the spelling to the
    /// reader takes it from here and the two never disagree.
    pub fn repeater(&self, kind: PlanningKind) -> Option<&str> {
        self.block.planning(kind)?.repeater()
    }

    pub fn date(&self, kind: PlanningKind) -> Option<NaiveDate> {
        self.planned(kind).map(|planned| planned.day)
    }

    /// The earliest day the task asks for attention: the day it is planned for — an explicit
    /// SCHEDULED date, or the journal day it was written on — pulled forward by an earlier deadline.
    pub fn effective_date(&self) -> Option<NaiveDate> {
        self.effective_date_with_kind().map(|(date, _)| date)
    }

    pub(super) fn effective_date_with_kind(&self) -> Option<(NaiveDate, DateKind)> {
        self.date(PlanningKind::Scheduled)
            .map(|date| (date, DateKind::Scheduled))
            .or_else(|| self.journal_date().map(|date| (date, DateKind::Written)))
            .into_iter()
            .chain(
                self.date(PlanningKind::Deadline)
                    .map(|date| (date, DateKind::Deadline)),
            )
            .min()
    }

    /// Every day the calendar shows the task on, at most one entry per day.
    ///
    /// The journal day survives an explicit plan or deadline, because the calendar answers both
    /// "when did this enter the list" and "when is it planned or due". Two kinds on one day
    /// collapse into the stronger one: a deadline over a plan over the journal day.
    pub fn calendar_dates(&self) -> impl Iterator<Item = (NaiveDate, DateKind)> {
        let mut days = BTreeMap::<NaiveDate, DateKind>::new();
        for (day, kind) in [
            (self.journal_date(), DateKind::Written),
            (self.date(PlanningKind::Scheduled), DateKind::Scheduled),
            (self.date(PlanningKind::Deadline), DateKind::Deadline),
        ] {
            let Some(day) = day else { continue };
            days.entry(day)
                .and_modify(|shown| {
                    if kind.precedence() > shown.precedence() {
                        *shown = kind;
                    }
                })
                .or_insert(kind);
        }
        days.into_iter()
    }

    pub(super) fn from_block(
        block: QueryBlock,
        facts: MatchFacts,
        local_times: &mut HashMap<NaiveDateTime, Option<i64>>,
    ) -> Option<Self> {
        let status = block.task_marker()?;
        let logbook_time = (!active(status))
            .then(|| terminal_logbook_time(&facts, local_times))
            .flatten();
        let mut seen = HashSet::new();
        let tags = facts
            .content_tags
            .into_iter()
            .chain(facts.property_tags)
            .filter_map(|name| {
                let key = page_name_key(&name);
                seen.insert(key.clone()).then_some(Tag { name, key })
            })
            .collect();
        let (_, title, continuation) = title_parts(block.text(), status);
        let directives = content_sections(continuation)
            .filter_map(|section| match section {
                ContentSection::Directive(directive) => visible_directive_source(directive),
                ContentSection::Text(_) => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let title = if title.is_empty() {
            "Untitled task"
        } else {
            title
        }
        .to_owned();
        let id = TaskId::of(&block);
        Some(Self {
            id,
            fold: BlockFold::new(block.selector().clone(), false),
            block,
            journal_date: None,
            ancestors: Arc::default(),
            ancestor_tasks: Arc::default(),
            page_version: None,
            children: Arc::default(),
            outline: Arc::default(),
            directives,
            logbook_time,
            tags,
            page_refs: facts.content_page_refs.into(),
            block_refs: facts.content_block_refs.into(),
            title,
            status,
        })
    }

    pub fn title_text(&self) -> &str {
        title_parts(self.block.text(), self.status).1
    }

    pub fn directives(&self) -> &str {
        &self.directives
    }

    /// The raw Markdown of the task block, including property lines.
    pub fn block_text(&self) -> &str {
        self.block.text()
    }

    pub(crate) fn references(&self) -> (&[String], &[String]) {
        (&self.page_refs, &self.block_refs)
    }

    pub fn editable_text(&self) -> String {
        editable_parts(self.block.text(), self.status).text()
    }
}

/// The first visible prose line and the displayable directives in a nested bullet's preview.
///
/// A block's text can hold property lines and drawers, which describe the bullet rather than say
/// anything, so the first other line with content is the one worth showing. Logseq Graph decides
/// which lines are properties; a drawer is a `:NAME:` line, its name free of colons and whitespace
/// as in Logseq's grammar, closed by a later `:END:`.
pub(super) fn preview_text(content: &str) -> Option<String> {
    let mut has_prose = false;
    let mut sections = Vec::new();
    let mut drawer = None;
    for section in content_sections(content.trim_start()) {
        match section {
            ContentSection::Text(text) => {
                for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                    if let Some((start, had_prose)) = drawer {
                        if line.eq_ignore_ascii_case(":END:") {
                            sections.truncate(start);
                            has_prose = had_prose;
                            drawer = None;
                            continue;
                        }
                    } else if is_drawer_open(line) {
                        drawer = Some((sections.len(), has_prose));
                    }
                    if !has_prose {
                        sections.push(line);
                        has_prose = true;
                    }
                }
            }
            ContentSection::Directive(directive) => {
                sections.extend(visible_directive_source(directive));
            }
        }
    }
    (!sections.is_empty()).then(|| sections.join("\n"))
}

fn visible_directive_source(directive: DirectiveBlock<'_>) -> Option<&str> {
    match directive.kind {
        DirectiveKind::Comment => return None,
        DirectiveKind::Export => {
            let format = directive.options.split_ascii_whitespace().next()?;
            if !format.eq_ignore_ascii_case("html") && !format.eq_ignore_ascii_case("latex") {
                return None;
            }
        }
        _ => {}
    }
    Some(directive.source.trim_end_matches(['\r', '\n']))
}

fn is_drawer_open(line: &str) -> bool {
    line.strip_prefix(':')
        .and_then(|rest| rest.strip_suffix(':'))
        .is_some_and(|name| {
            !name.is_empty() && !name.contains(|ch: char| ch == ':' || ch.is_whitespace())
        })
}

pub(super) fn parent_title(text: &str) -> &str {
    TaskMarker::leading(text).map_or_else(
        || text.lines().next().unwrap_or_default().trim(),
        |marker| title_parts(text, marker).1,
    )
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

fn terminal_logbook_time(
    facts: &MatchFacts,
    local_times: &mut HashMap<NaiveDateTime, Option<i64>>,
) -> Option<i64> {
    fn written_time(stamp: &str) -> Option<NaiveDateTime> {
        let mut parts = stamp.split_ascii_whitespace();
        let day = NaiveDate::parse_from_str(parts.next()?, "%Y-%m-%d").ok()?;
        parts.next()?;
        let time = parts.next()?;
        let time = NaiveTime::parse_from_str(time, "%H:%M:%S")
            .or_else(|_| NaiveTime::parse_from_str(time, "%H:%M"))
            .ok()?;
        Some(day.and_time(time))
    }
    let mut instant = |at| {
        *local_times.entry(at).or_insert_with(|| {
            Local
                .from_local_datetime(&at)
                .earliest()
                .map(|time| time.timestamp_micros())
        })
    };

    facts
        .clocks
        .iter()
        .filter_map(|clock| {
            let end = clock.end?;
            let date = end.day();
            let day = NaiveDate::from_ymd_opt(date.year() as i32, date.month(), date.day())?;
            let (hour, minute, second) = end.time();
            instant(day.and_hms_opt(hour.into(), minute.into(), second.into())?)
        })
        .max()
        .or_else(|| {
            facts
                .completion_stamps
                .iter()
                .filter_map(|stamp| instant(written_time(stamp)?))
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
    'body: for section in content_sections(rest.strip_prefix('\n').unwrap_or(rest)) {
        let text = match section {
            ContentSection::Text(text) => text,
            ContentSection::Directive(directive) => {
                body_end += 1 + directive.source.trim_end_matches('\n').len();
                continue;
            }
        };
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with([':', '<', '`', '~']) {
                break 'body;
            }
            let probe = editable_facts(&format!("TODO item\n{trimmed}"));
            let [block] = probe.blocks() else { break 'body };
            if !block.properties().is_empty() {
                break 'body;
            }
            let width = 1 + line.trim_end_matches('\n').len();
            if block.timestamps() != Default::default() {
                if body_end != planning_end {
                    break 'body;
                }
                planning_end += width;
                body_end = planning_end;
            } else {
                body_end += width;
            }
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

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use std::path::PathBuf;

    use super::*;
    use crate::tasks::{Change, TaskStore};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
    }

    fn graph(source: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(&file, source).unwrap();
        (tmp, root, file)
    }

    #[test]
    fn an_idless_task_has_a_hash_id_and_an_ephemeral_reference() {
        let source = "- TODO Write docs\n  - A note\n";
        let (tmp, root, file) = graph(source);
        let index = tmp.path().join("index.sqlite");
        let mut store = TaskStore::open_at(&root, &index).unwrap();
        let task = store.list(day(), true).unwrap().remove(0);

        assert!(task.id().as_ref().starts_with("block:"), "{}", task.id());
        assert!(
            task.reference_id().starts_with("ephemeral:"),
            "{}",
            task.reference_id()
        );
        assert_eq!(task.activity_key(), task.id().as_ref());
        assert_eq!(task.title_text(), "Write docs");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("id::"));

        // The hash id is a function of page, position and text, so a reload of unchanged bytes
        // reproduces it; the ephemeral reference is projection-scoped and survives that reload.
        let reloaded = store.list(day(), false).unwrap().remove(0);
        assert_eq!(reloaded.id(), task.id());
        assert_eq!(reloaded.reference_id(), task.reference_id());

        // A status edit changes the block's bytes and therefore its hash id, while the position
        // is still the same block. It also rotates the ephemeral reference; `refresh_reference`
        // remaps the old spelling so a caller that held it can still address the task.
        store
            .edit(&task, Change::Status(TaskMarker::Doing))
            .unwrap();
        let after = store.list(day(), false).unwrap().remove(0);
        assert!(after.id().as_ref().starts_with("block:"));
        assert_ne!(after.id(), task.id());
        assert!(task.same_position(&after));
        assert!(!task.same_text(&after));
        assert!(after.reference_id().starts_with("ephemeral:"));
        assert_ne!(after.reference_id(), task.reference_id());
        assert_eq!(
            store.refresh_reference(&task, day()).unwrap(),
            after.reference_id()
        );
        assert_eq!(store.resolve_id(&task.reference_id()), after.reference_id());
        assert!(!std::fs::read_to_string(&file).unwrap().contains("id::"));
    }

    #[test]
    fn identical_idless_tasks_still_have_distinct_hash_ids() {
        let (tmp, root, _) = graph("- TODO Same\n- TODO Same\n- TODO Same\n");
        let index = tmp.path().join("index.sqlite");
        let mut store = TaskStore::open_at(&root, &index).unwrap();
        let tasks = store.list(day(), true).unwrap();

        let ids: HashSet<_> = tasks.iter().map(|task| task.id().clone()).collect();
        let references: HashSet<_> = tasks.iter().map(Task::reference_id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(references.len(), 3);
        for task in &tasks {
            assert_eq!(task.activity_key(), task.id().as_ref());
            assert!(task.id().as_ref().starts_with("block:"));
            assert!(task.reference_id().starts_with("ephemeral:"));
        }
    }

    #[test]
    fn a_hash_id_survives_an_index_rebuild_but_an_ephemeral_reference_does_not() {
        let (tmp, root, file) = graph("- TODO Keep me\n");
        let first_index = tmp.path().join("first.sqlite");
        let mut store = TaskStore::open_at(&root, &first_index).unwrap();
        let before = store.list(day(), true).unwrap().remove(0);
        drop(store);

        // A fresh SQLite index mints new random ephemeral ids, while the hash id is derived from
        // the Markdown alone: activity logs keep matching, MCP references do not.
        let second_index = tmp.path().join("second.sqlite");
        let mut rebuilt = TaskStore::open_at(&root, &second_index).unwrap();
        let after = rebuilt.list(day(), true).unwrap().remove(0);
        assert_eq!(after.id(), before.id());
        assert_ne!(after.reference_id(), before.reference_id());
        assert!(
            !rebuilt
                .list(day(), false)
                .unwrap()
                .iter()
                .any(|task| task.reference_id() == before.reference_id())
        );
        assert!(!std::fs::read_to_string(&file).unwrap().contains("id::"));
    }
}
