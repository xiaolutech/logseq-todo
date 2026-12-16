use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, NaiveDate};
use logseq_graph::domain::{
    Backlink, BlockId, BlockSelector, BlockView, FactPage, JournalDate, PageCommit, PageOperation,
    PageVersion, QueryContext, QueryExpr, Read, RootedSnapshot, TaskEdit, TaskMarker, TaskTime,
    page_name_key,
};
use logseq_graph::engine::{Freshness, Graph, MoveTarget, OpenOptions, WriteError};
use logseq_graph::source::{PreferredWorkflow, SourceError};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::change::{
    BlockAt, BlockEdit, Change, SourceAssignment, StaleReference, StatusUndo, TaskEditError,
    write_error,
};
use super::task::{
    BlockFold, ChildBullet, OutlineEntry, Task, TaskId, editable_facts, editable_parts,
    parent_title, preview_text,
};
use super::view::status_group;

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

const URL_COMPONENT: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

// Logseq 0.10.15 uses decodeURI for the graph path, so reserved path characters must stay literal.
const GRAPH_PATH: &percent_encoding::AsciiSet = &URL_COMPONENT
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b':')
    .remove(b';')
    .remove(b'=')
    .remove(b'@');

pub struct TaskStore {
    pub(super) graph: Graph,
    root: PathBuf,
    /// Hash ids become durable ids once MCP grants a block its `id::`.
    id_remap: HashMap<String, String>,
    task_groups: HashMap<String, TaskGroup>,
    task_groups_instance: String,
}

struct TaskGroup {
    revision: u64,
    version: PageVersion,
    tasks: Vec<Task>,
}

impl TaskStore {
    pub fn open(path: &Path) -> Result<Self> {
        let root =
            dunce::canonicalize(path).with_context(|| format!("Cannot open {}", path.display()))?;
        let index =
            crate::paths::index(&root).context("Could not locate the app's cache directory")?;
        Self::open_index(root, &index)
    }

    /// Open a graph whose SQLite index lives at `index` instead of the app cache directory.
    ///
    /// Meant for tests and tools: they can keep the index inside their own temporary directory, so
    /// a throwaway graph never leaves an index behind in the user's cache. [`Self::open`] keeps
    /// deriving the index path from the cache directory.
    pub fn open_at(root: &Path, index: &Path) -> Result<Self> {
        let root =
            dunce::canonicalize(root).with_context(|| format!("Cannot open {}", root.display()))?;
        Self::open_index(root, index)
    }

    fn open_index(root: PathBuf, index: &Path) -> Result<Self> {
        let graph = Graph::open(OpenOptions::new(&root, index).with_skip_unreadable_pages(true))?;
        Ok(Self {
            graph,
            root,
            id_remap: HashMap::new(),
            task_groups: HashMap::new(),
            task_groups_instance: String::new(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn preferred_workflow(&self) -> Result<PreferredWorkflow> {
        Ok(self.graph.preferred_workflow()?)
    }

    pub fn set_preferred_workflow(&self, workflow: PreferredWorkflow) -> Result<()> {
        Ok(self.graph.set_preferred_workflow(workflow)?)
    }

    pub fn skipped_pages(&self) -> impl Iterator<Item = &Path> {
        self.graph.skipped_pages()
    }

    /// Resolve a Logseq URL and report the new task identity if this call assigned a block id.
    pub fn source_link(&mut self, task: &Task) -> Result<(String, Option<SourceAssignment>)> {
        self.source_link_with_id_write(task, |graph, selector, id| {
            Ok(graph.upsert_block_property(selector, "id", id)?)
        })
    }

    fn source_link_with_id_write(
        &mut self,
        task: &Task,
        write_id: impl FnOnce(&mut Graph, &BlockSelector, &str) -> Result<Read<BlockView>>,
    ) -> Result<(String, Option<SourceAssignment>)> {
        let name = self
            .root
            .file_name()
            .and_then(|name| name.to_str())
            .context("Graph folder has no valid name")?;
        let graph = utf8_percent_encode(name, GRAPH_PATH);
        let page = || {
            (
                format!(
                    "logseq://graph/{graph}?page={}",
                    utf8_percent_encode(task.page(), URL_COMPONENT)
                ),
                None,
            )
        };
        let selector = task.block.selector();
        let Ok(snapshot) = self.graph.block_snapshot(selector) else {
            return Ok(page());
        };
        let Some(snapshot) = snapshot.into_value() else {
            return Ok(page());
        };
        if let Some(id) = selector.durable_id() {
            return Ok((format!("logseq://graph/{graph}?block-id={id}"), None));
        }
        let block = snapshot.root();
        if block.text().contains('\n')
            || block
                .properties()
                .iter()
                .any(|property| property.normalized_key() == "id")
        {
            return Ok(page());
        }
        let uuid = Uuid::new_v4().to_string();
        let edited = match write_id(&mut self.graph, selector, &uuid) {
            Ok(edited) => edited,
            Err(error)
                if matches!(
                    write_error(&error),
                    Some(
                        WriteError::OverwrittenAfterWrite { .. }
                            | WriteError::Source(
                                SourceError::ReplacementConflict { .. }
                                    | SourceError::ReplacementInterrupted { .. }
                            )
                    )
                ) =>
            {
                return Err(error);
            }
            Err(_) => return Ok(page()),
        };
        let revision = edited.meta().revision();
        let edited = edited.into_value();
        let id = edited
            .durable_id()
            .context("The saved block does not have a UUID")?;
        Ok((
            format!("logseq://graph/{graph}?block-id={id}"),
            Some(SourceAssignment {
                id: TaskId::durable(id),
                undo_rebase: self
                    .status_snapshot_at(edited.selector(), edited.page(), Some(revision))
                    .map(|after| (snapshot.version().clone(), after)),
            }),
        ))
    }

    pub fn list(&mut self, today: NaiveDate, refresh: bool) -> Result<Vec<Task>> {
        let day = JournalDate::new(i64::from(today.year()), today.month(), today.day())
            .context("Date is outside the Logseq calendar")?;
        let freshness = if refresh {
            Freshness::CheckNow
        } else {
            Freshness::LastScan
        };
        let answer = self.graph.reads(freshness).query_block_facts(
            &QueryExpr::Task(TaskMarker::ALL.to_vec()),
            &QueryContext::new(day, u32::MAX),
        )?;
        if answer.meta().instance_id() != self.task_groups_instance {
            self.task_groups.clear();
            self.task_groups_instance = answer.meta().instance_id().to_owned();
        }
        let answer = answer.into_value();
        ensure!(
            answer.matches.iter().all(|hit| hit.facts.is_some()),
            TaskEditError::Stale
        );
        let mut groups = HashMap::with_capacity(answer.pages.len());
        let mut tasks = Vec::with_capacity(answer.matches.len());
        let mut local_times = HashMap::new();
        let mut matches = answer.matches.into_iter().peekable();
        while let Some(hit) = matches.next() {
            let name = hit.block.page().to_owned();
            let page = &answer.pages[&name];
            let revision = page.metadata.revision();
            let hits = std::iter::once(hit).chain(std::iter::from_fn(|| {
                matches.next_if(|hit| hit.block.page() == name)
            }));
            let group = match self.task_groups.remove(&name) {
                Some(group) if group.revision == revision && group.version == page.version => {
                    hits.for_each(drop);
                    group
                }
                _ => {
                    let mut tasks: Vec<_> = hits
                        .filter_map(|hit| Task::from_block(hit.block, hit.facts?, &mut local_times))
                        .collect();
                    Self::build_task_outlines(page, &mut tasks);
                    TaskGroup {
                        revision,
                        version: page.version.clone(),
                        tasks,
                    }
                }
            };
            tasks.extend_from_slice(&group.tasks);
            groups.insert(name, group);
        }
        self.task_groups = groups;
        Ok(tasks)
    }

    fn build_task_outlines(page: &FactPage, tasks: &mut [Task]) {
        let identities: HashMap<_, _> = tasks
            .iter()
            .map(|task| (task.block.preorder(), task.id().clone()))
            .collect();
        for task in tasks {
            let preorder = task.block.preorder();
            task.journal_date = page
                .metadata
                .journal_date()
                .and_then(|day| NaiveDate::from_ymd_opt(day.year() as i32, day.month(), day.day()));
            let ancestors = page.ancestors(preorder);
            task.ancestors = ancestors
                .iter()
                .map(|parent| parent_title(parent.block.text()).to_owned())
                .collect();
            task.ancestor_tasks = ancestors
                .iter()
                .map(|parent| identities.get(&parent.block.preorder()).cloned())
                .collect();
            task.fold.collapsed = page.blocks()[preorder as usize].collapsed;
            task.page_version = Some(page.version.clone());
            let mut pending: Vec<_> = page.children(preorder).collect();
            pending.reverse();
            let (mut children, mut outline) = (Vec::new(), Vec::new());
            while let Some(child) = pending.pop() {
                let pos = child.block.preorder();
                let id = identities.get(&pos).cloned();
                let text = preview_text(&child.editable_text);
                let has_children = page.children(pos).next().is_some();
                if text.is_some() || has_children {
                    let bullet = ChildBullet {
                        text: text.unwrap_or_default(),
                        level: child.block.depth() - task.block.depth(),
                    };
                    if id.is_none() && !bullet.text.is_empty() {
                        children.push(bullet.clone());
                    }
                    outline.push(OutlineEntry {
                        bullet,
                        task: id.clone(),
                        fold: BlockFold::new(child.block.selector().clone(), child.collapsed),
                        position: u64::from(pos) + 1,
                        source: child.editable_text.clone(),
                        has_children,
                    });
                }
                if id.is_none() {
                    let start = pending.len();
                    pending.extend(page.children(pos));
                    pending[start..].reverse();
                }
            }
            task.children = children.into();
            task.outline = outline.into();
        }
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
        self.edit_with_time(task, change, None)
    }

    fn edit_with_time(
        &mut self,
        task: &Task,
        change: Change,
        now: Option<TaskTime>,
    ) -> Result<Option<StatusUndo>> {
        // A repeater is written from its canonical spelling, which the edit borrows; the string
        // lives here, beside the edit it belongs to, rather than leaking for the process lifetime.
        let repeater;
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
            Change::Repeat(kind, repeat) => {
                if repeat.is_some() && task.planned(kind).is_none() {
                    return Err(TaskEditError::RepeatNeedsDate.into());
                }
                repeater = repeat.map(|repeat| repeat.spelling());
                TaskEdit::SetRepeater {
                    kind,
                    repeater: repeater.as_deref(),
                }
            }
            Change::Title(title) => return self.edit_title(task, &title).map(|()| None),
            Change::FoldBlock(block, collapsed) => {
                self.graph.set_block_collapsed(&block.selector, collapsed)?;
                return Ok(None);
            }
            Change::Block(edit) => return self.edit_block(task, edit).map(|()| None),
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
        let selector = task.block.selector();
        let edited = match now {
            Some(now) => self.graph.edit_task_at(selector, edit, now)?,
            None => self.graph.edit_task(selector, edit)?,
        }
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

    pub fn status_undo_is_current(&mut self, undo: &StatusUndo) -> bool {
        self.graph
            .page_versions(undo.after.page())
            .ok()
            .and_then(|versions| versions.into_value())
            .is_some_and(|versions| versions.disk() == Some(undo.after.version()))
    }

    fn status_snapshot(
        &mut self,
        selector: &logseq_graph::domain::BlockSelector,
        page: &str,
    ) -> Option<RootedSnapshot> {
        self.status_snapshot_at(selector, page, None)
    }

    fn status_snapshot_at(
        &mut self,
        selector: &logseq_graph::domain::BlockSelector,
        page: &str,
        revision: Option<u64>,
    ) -> Option<RootedSnapshot> {
        let version = self.graph.page_versions(page).ok()?;
        if revision.is_some_and(|expected| expected != version.meta().revision()) {
            return None;
        }
        let version = version.into_value()?;
        let snapshot = self.graph.block_snapshot(selector).ok()?.into_value()?;
        (snapshot.version() == version.index()).then_some(snapshot)
    }

    /// The snapshot every text write commits against, or `None` when the page moved on.
    ///
    /// The page's version and the block's own bytes are read as one pair, so a commit either lands
    /// on the file the caller saw or is refused as stale. `edit_title` and the bullet tools share
    /// this check; only the metadata rules after it differ.
    fn current_snapshot(
        &mut self,
        page: &str,
        selector: &BlockSelector,
    ) -> Result<Option<RootedSnapshot>> {
        self.current_snapshot_at(page, selector, None)
    }

    fn current_snapshot_at(
        &mut self,
        page: &str,
        selector: &BlockSelector,
        revision: Option<u64>,
    ) -> Result<Option<RootedSnapshot>> {
        let versions = self.graph.page_versions(page)?;
        if revision.is_some_and(|expected| expected != versions.meta().revision()) {
            return Ok(None);
        }
        let versions = versions.into_value();
        let snapshot = self.graph.block_snapshot(selector)?;
        if revision.is_some_and(|expected| expected != snapshot.meta().revision()) {
            return Ok(None);
        }
        let snapshot = snapshot.into_value();
        Ok(match (versions, snapshot) {
            (Some(versions), Some(snapshot)) if snapshot.version() == versions.index() => {
                Some(snapshot)
            }
            _ => None,
        })
    }

    fn edit_block(&mut self, task: &Task, edit: BlockEdit) -> Result<()> {
        let live = self.graph.page_versions(task.page())?.into_value();
        ensure!(
            live.as_ref().is_some_and(|versions| {
                let read = task.page_version.as_ref();
                Some(versions.index()) == read && versions.disk() == read
            }),
            TaskEditError::Stale
        );
        let outline = task.outline();
        let entry = |at: &BlockAt| {
            outline
                .get(at.index)
                .filter(|entry| entry.source == at.text)
                .ok_or(TaskEditError::Stale)
        };
        let line = |text: &str| {
            ensure!(!text.contains(['\n', '\r']), TaskEditError::InvalidTitle);
            Ok(())
        };
        match edit {
            BlockEdit::Text(at, text) => {
                // The page operation replaces the editable text and keeps every property line.
                let selector = entry(&at)?.fold.selector.clone();
                let snapshot = self
                    .current_snapshot(task.page(), &selector)?
                    .context(TaskEditError::Stale)?;
                self.graph.commit_page(&PageCommit::new(
                    snapshot.page(),
                    snapshot.version().clone(),
                    vec![PageOperation::EditText {
                        block: snapshot.root().child_path().to_vec(),
                        text,
                    }],
                ))?;
            }
            BlockEdit::InsertAfter(at, text) => {
                line(&text)?;
                let anchor = entry(&at)?.fold.selector.clone();
                self.graph
                    .insert_block(MoveTarget::After(anchor), text.trim())?;
            }
            BlockEdit::Append(text) => {
                line(&text)?;
                self.graph.insert_block(
                    MoveTarget::LastChildOf(task.block.selector().clone()),
                    text.trim(),
                )?;
            }
            BlockEdit::Remove(at) => {
                let target = entry(&at)?;
                ensure!(
                    target.task.is_none() && !target.has_children,
                    TaskEditError::Stale
                );
                self.graph.remove_block(&target.fold.selector)?;
            }
            BlockEdit::Indent(at) => {
                let target = entry(&at)?;
                let level = target.bullet.level;
                let sibling = outline[..at.index]
                    .iter()
                    .rev()
                    .take_while(|entry| entry.bullet.level >= level)
                    .find(|entry| entry.bullet.level == level)
                    .ok_or(TaskEditError::Stale)?;
                self.graph.move_block(
                    &target.fold.selector,
                    MoveTarget::LastChildOf(sibling.fold.selector.clone()),
                )?;
            }
            BlockEdit::Outdent(at) => {
                let target = entry(&at)?;
                let level = target.bullet.level;
                ensure!(level > 1, TaskEditError::Stale);
                let parent = outline[..at.index]
                    .iter()
                    .rev()
                    .find(|entry| entry.bullet.level < level)
                    .ok_or(TaskEditError::Stale)?;
                self.graph.move_block(
                    &target.fold.selector,
                    MoveTarget::After(parent.fold.selector.clone()),
                )?;
            }
        }
        Ok(())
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
        let snapshot = self
            .current_snapshot(task.page(), task.block.selector())?
            .context(TaskEditError::Stale)?;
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

/// A page as the MCP read tools expose it.
#[derive(Clone, Debug)]
pub struct PageInfo {
    pub name: String,
    pub journal_date: Option<NaiveDate>,
    pub block_count: u32,
}

/// A page that references another page through `[[...]]`.
#[derive(Clone, Debug)]
pub struct BacklinkInfo {
    pub page: String,
    pub text: String,
}

/// The reference of a child appended by the MCP server, and of its parent after the write.
#[derive(Clone, Debug)]
pub struct AppendResult {
    pub id: String,
    pub parent_id: String,
}

/// A task whose block was written but whose metadata was not.
///
/// Reported instead of a bare failure so a caller does not retry a create that already happened.
#[derive(Debug)]
pub struct PartialCreate {
    pub page: String,
    pub error: anyhow::Error,
}

impl std::fmt::Display for PartialCreate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "The task was written to {} but its metadata was not: {}. Do not retry blindly.",
            self.page, self.error
        )
    }
}

impl std::error::Error for PartialCreate {}

/// Where a new task belongs.
#[derive(Clone, Copy, Debug)]
pub enum NewTaskParent<'a> {
    /// On a page, addressed by name, at the page root.
    Page(&'a str),
    /// On a journal day, whose page name the graph decides, at the page root.
    Journal(NaiveDate),
    /// Under a top-level section bullet on a page, addressed by name.
    Section { page: &'a str, section: &'a str },
    /// Under a top-level section bullet on a journal day.
    JournalSection { date: NaiveDate, section: &'a str },
    /// Under an existing task, as its last child.
    Task(&'a str),
}

pub struct CreateResult {
    pub id: String,
    pub page: String,
    pub parent_id: Option<String>,
    /// The section the task was placed under, or `None` when it went to the page root.
    pub section: Option<String>,
}

impl TaskStore {
    /// Pages known to the graph, including pages that only exist as link targets.
    pub fn pages(&mut self) -> Result<Vec<PageInfo>> {
        let pages = self.graph.reads(Freshness::LastScan).pages()?.into_value();
        Ok(pages
            .into_iter()
            .map(|page| PageInfo {
                name: page.name().to_owned(),
                journal_date: page.journal_date().and_then(|day| {
                    NaiveDate::from_ymd_opt(day.year() as i32, day.month(), day.day())
                }),
                block_count: page.block_count(),
            })
            .collect())
    }

    /// Pages that reference `page` through `[[...]]`, with one representative block each.
    pub fn backlinks(&mut self, page: &str) -> Result<Vec<BacklinkInfo>> {
        let links = self
            .graph
            .reads(Freshness::LastScan)
            .backlinks(page)?
            .into_value();
        Ok(links
            .into_iter()
            .map(|link: Backlink| BacklinkInfo {
                page: link.page().to_owned(),
                text: link.text().to_owned(),
            })
            .collect())
    }

    /// Resolve a `((uuid))` block reference into a tool-shaped value.
    pub fn resolve_ref(&mut self, id: &str) -> Result<Value> {
        let id = BlockId::parse(id)?;
        let answer = self.graph.resolve_block_ref(&id)?.into_value();
        Ok(match answer {
            logseq_graph::domain::BlockRefResolution::Missing => json!({ "status": "missing" }),
            logseq_graph::domain::BlockRefResolution::Ambiguous { pages } => {
                json!({ "status": "ambiguous", "pages": pages })
            }
            logseq_graph::domain::BlockRefResolution::Found { page, block } => {
                json!({
                    "status": "found",
                    "page": page,
                    "text": block.text(),
                })
            }
        })
    }

    /// Resolve an id that may have been upgraded from a hash to a durable id by an MCP write.
    pub fn resolve_id(&self, id: &str) -> String {
        self.id_remap
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    /// Append one progress note after validating every caller-controlled field.
    pub fn append_child(
        &mut self,
        task_id: &str,
        text: &str,
        today: NaiveDate,
    ) -> Result<AppendResult> {
        ensure!(
            !text.contains(['\n', '\r']) && !text.trim().is_empty(),
            "Progress must be one nonempty line"
        );
        ensure!(
            is_valid_note_line(text.trim()),
            "Progress must be a note, not a task or property"
        );
        let resolved = self.resolve_id(task_id);
        self.insert_under_task(&resolved, text, today)
    }

    /// Create one task on a page, on a journal day, or under an existing task.
    ///
    /// The page is created when the graph has no such page yet, and a journal day gets the graph's
    /// own journal file name rather than a guessed one. A named section places the task under the
    /// page's top-level bullet of that name; when there is none, the task goes to the page root, so
    /// no section bullet is ever created here. The new block is the caller's text and nothing else:
    /// no property of the app's own (ADR-0016).
    pub fn create_task(
        &mut self,
        parent: NewTaskParent<'_>,
        title: &str,
        marker: TaskMarker,
        today: NaiveDate,
    ) -> Result<CreateResult> {
        let title = title.trim();
        ensure!(
            !title.is_empty() && !title.contains(['\n', '\r']),
            "A task title must be one nonempty line"
        );
        let text = format!("{} {title}", marker.as_str());
        let facts = editable_facts(&text);
        ensure!(
            facts.blocks().len() == 1
                && facts.blocks()[0].task_marker() == Some(marker)
                && !facts.blocks()[0].editable_text().trim().is_empty(),
            "The title must not begin with a task marker"
        );
        if let NewTaskParent::Task(id) = parent {
            let resolved = self.resolve_id(id);
            let insert = self.insert_under_task(&resolved, &text, today)?;
            let page = self
                .list(today, false)
                .unwrap_or_default()
                .into_iter()
                .find(|task| task.reference_id() == insert.id)
                .map_or_else(String::new, |task| task.page().to_owned());
            return Ok(CreateResult {
                id: insert.id,
                page,
                parent_id: Some(insert.parent_id),
                section: None,
            });
        }
        let (page, section) = match parent {
            NewTaskParent::Page(name) => (self.ensure_page(Some(name), None)?, None),
            NewTaskParent::Journal(date) => (self.ensure_page(None, Some(date))?, None),
            NewTaskParent::Section {
                page: name,
                section,
            } => (self.ensure_page(Some(name), None)?, Some(section)),
            NewTaskParent::JournalSection { date, section } => {
                (self.ensure_page(None, Some(date))?, Some(section))
            }
            NewTaskParent::Task(_) => unreachable!("handled above"),
        };
        match section {
            Some(name) => self.create_in_section(page, name, &text),
            None => self.create_at_root(page, &text),
        }
    }

    /// The first top-level block whose first line names `section`, if the page has one.
    ///
    /// A block's text carries its property lines too, so only the first line is the title a caller
    /// names: a section with `collapsed:: true` still matches `collapsed`-free input.
    fn section_selector(&mut self, page: &str, section: &str) -> Result<Option<BlockSelector>> {
        let blocks = self
            .graph
            .reads(Freshness::LastScan)
            .page_blocks(page)?
            .into_value()
            .unwrap_or_default();
        Ok(blocks
            .into_iter()
            .find(|block| {
                block.parent_preorder().is_none()
                    && block.text().lines().next().unwrap_or_default().trim() == section
            })
            .map(|block| block.selector().clone()))
    }

    /// The ephemeral reference of the block a page-root append just wrote.
    ///
    /// The block exists by the time this runs, so a failure here must not read as "nothing
    /// happened": a retry would add the task a second time.
    fn root_reference(&mut self, page: &str, revision: u64) -> Result<String> {
        let blocks = self.graph.reads(Freshness::LastScan).page_blocks(page)?;
        ensure!(blocks.meta().revision() == revision, TaskEditError::Stale);
        let blocks = blocks.into_value().unwrap_or_default();
        let last = blocks
            .iter()
            .rev()
            .find(|block| block.parent_preorder().is_none())
            .context("The new task is not on its page after the write")?;
        // No `id::` is written: the reference is the block's ephemeral spelling at this
        // revision, which expires rather than aliasing a block that moved.
        let ephemeral = last
            .selector()
            .ephemeral_id()
            .context("The new block was not minted an identity")?;
        Ok(format!("ephemeral:{ephemeral}"))
    }

    /// The caller's answer for a page-root create, including the "already written" failure.
    fn create_at_root(&mut self, page: String, text: &str) -> Result<CreateResult> {
        let revision = self.graph.append_block(&page, text)?.meta().revision();
        match self.root_reference(&page, revision) {
            Ok(id) => Ok(CreateResult {
                id,
                page,
                parent_id: None,
                section: None,
            }),
            Err(error) => Err(anyhow::Error::new(PartialCreate { page, error })),
        }
    }

    /// Place a task under a section bullet, falling back to the page root when none is found.
    fn create_in_section(
        &mut self,
        page: String,
        section: &str,
        text: &str,
    ) -> Result<CreateResult> {
        let Some(selector) = self.section_selector(&page, section)? else {
            return self.create_at_root(page, text);
        };
        let inserted = self
            .graph
            .insert_block(MoveTarget::LastChildOf(selector), text)?
            .into_value();
        let ephemeral = inserted
            .ephemeral_id()
            .context("The inserted block was not minted an identity");
        match ephemeral {
            Ok(ephemeral) => Ok(CreateResult {
                id: format!("ephemeral:{ephemeral}"),
                page,
                parent_id: None,
                section: Some(section.to_owned()),
            }),
            Err(error) => Err(anyhow::Error::new(PartialCreate { page, error })),
        }
    }

    /// The page a new task goes on, creating it when the graph has none.
    fn ensure_page(&mut self, name: Option<&str>, date: Option<NaiveDate>) -> Result<String> {
        let pages = self.pages()?;
        if let Some(date) = date {
            if let Some(page) = pages.iter().find(|page| page.journal_date == Some(date)) {
                return Ok(page.name.clone());
            }
            let created = self
                .graph
                .create_journal(
                    JournalDate::new(i64::from(date.year()), date.month(), date.day())
                        .context("Journal date is outside the supported calendar")?,
                )?
                .into_value();
            return Ok(created.name().to_owned());
        }
        let name = name.context("A page name or a journal date is required")?;
        if let Some(page) = pages
            .iter()
            .find(|page| page_name_key(&page.name) == page_name_key(name))
        {
            // A page that exists only as a `[[link]]` target has no file, so there is nothing to
            // append to until its file is created.
            let metadata = self
                .graph
                .reads(Freshness::LastScan)
                .page_metadata(&page.name)?
                .into_value();
            if metadata.is_some_and(|metadata| metadata.has_file()) {
                return Ok(page.name.clone());
            }
            let created = self.graph.create_page(&page.name)?.into_value();
            return Ok(created.name().to_owned());
        }
        let created = self.graph.create_page(name)?.into_value();
        Ok(created.name().to_owned())
    }

    /// The id a task carries after an in-place edit, remapping the old one so a retry still
    /// resolves.
    ///
    /// A task without `id::` is named by an ephemeral selector, which the write itself changes, so
    /// the id read before the edit is stale the moment the edit lands. Matching on the page and the
    /// block's position finds the same task afterwards — a marker change does not move it.
    pub fn refresh_reference(&mut self, task: &Task, today: NaiveDate) -> Result<String> {
        let tasks = self.list(today, false)?;
        let Some(edited) = tasks.iter().find(|other| {
            other.page() == task.page()
                && other.block_position() == task.block_position()
                && other.title_text() == task.title_text()
        }) else {
            return Ok(task.reference_id());
        };
        let id = edited.reference_id();
        let old = task.reference_id();
        if id != old {
            // Point every earlier name straight at the current one: following a chain of aliases
            // one hop at a time would strand a caller that has been using the first id.
            for value in self.id_remap.values_mut() {
                if *value == old {
                    *value = id.clone();
                }
            }
            self.id_remap.insert(old, id.clone());
        }
        Ok(id)
    }

    /// Append one child block under a task, granting no `id::` to any block.
    ///
    /// The task is addressed through the selector its read already carries: a durable selector
    /// names the block across the write, and an ephemeral one is valid for the same reason any
    /// position read holds one — the answer of `insert_block` is the selector of the new block at
    /// the revision this write committed. Neither side of the write gains a property the user did
    /// not write; the returned id is the block's reference spelling, which expires instead of
    /// aliasing a shifted block, so a caller that keeps it re-lists before writing again.
    fn insert_under_task(
        &mut self,
        task_id: &str,
        text: &str,
        today: NaiveDate,
    ) -> Result<AppendResult> {
        let tasks = self.list(today, false)?;
        let task = tasks
            .iter()
            .find(|task| task.reference_id() == task_id)
            .ok_or_else(|| anyhow::Error::new(StaleReference))?;
        let parent_id = task.reference_id();
        let inserted = self
            .graph
            .insert_block(MoveTarget::LastChildOf(task.block.selector().clone()), text)?
            .into_value();
        let ephemeral = inserted
            .ephemeral_id()
            .context("The inserted block was not minted an identity")?;
        Ok(AppendResult {
            id: format!("ephemeral:{ephemeral}"),
            parent_id,
        })
    }
}

/// Whether one line of note text stays a non-task bullet even after `id::` is preserved below it.
fn is_valid_note_line(text: &str) -> bool {
    if text.is_empty() || text.contains(['\n', '\r']) {
        return false;
    }
    let plain = editable_facts(text);
    let with_id = editable_facts(&format!(
        "{text}\nid:: 00000000-0000-4000-8000-000000000000"
    ));
    plain.blocks().len() == 1
        && plain.blocks()[0].task_marker().is_none()
        && !plain.blocks()[0].editable_text().trim().is_empty()
        && with_id.blocks().len() == 1
        && with_id.blocks()[0].task_marker().is_none()
}

#[cfg(test)]
mod tests;
