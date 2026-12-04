use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, NaiveDate};
use logseq_graph::domain::{
    Backlink, BlockId, BlockRefResolution, BlockSelector, EphemeralId, JournalDate, PageCommit,
    PageOperation, QueryContext, QueryOutcome, RootedSnapshot, TaskEdit, TaskMarker, page_name_key,
};
use logseq_graph::engine::{Freshness, Graph, MoveTarget, OpenOptions};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::change::{BulletEditError, Change, SourceAssignment, StatusUndo, TaskEditError};
use super::task::{
    BlockFold, ChildBullet, OutlineEntry, Task, TaskId, bullet_version, editable_facts,
    editable_parts, parent_title, preview_text,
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
    graph: Graph,
    root: PathBuf,
    pages: HashMap<String, PageCache>,
    /// Hash ids become durable ids once MCP grants a block its `id::`.
    id_remap: HashMap<String, String>,
}

/// One page's ancestors and nested bullets, kept between listings.
///
/// The key is folded by [`page_name_key`], and every entry is only reused while the page still
/// answers the same revision, so a rewrite of any of its blocks is never mistaken for a cache hit.
struct PageCache {
    revision: Option<u64>,
    titles: HashMap<u32, Arc<[String]>>,
    children: HashMap<u32, Arc<[ChildBullet]>>,
    outlines: HashMap<u32, Arc<[OutlineEntry]>>,
    folds: HashMap<u32, bool>,
}

impl PageCache {
    fn matches(&self, revision: Option<u64>, tasks: &[Task], indices: &[usize]) -> bool {
        // A page with no revision is one the index only links, not one it projected: nothing about it
        // can be reused, so the entry never matches and the next read fills it again.
        let same_page = revision.is_some() && self.revision == revision;
        same_page
            && indices.iter().all(|&index| {
                let preorder = tasks[index].block.preorder();
                self.children.contains_key(&preorder)
                    && (tasks[index].block.depth() == 0 || self.titles.contains_key(&preorder))
            })
    }
}

struct OpenTask {
    preorder: u32,
    depth: u32,
    lines: Vec<ChildBullet>,
    outline: Vec<OutlineEntry>,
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
        let graph = Graph::open(OpenOptions::new(&root, index))?;
        Ok(Self {
            graph,
            root,
            pages: HashMap::new(),
            id_remap: HashMap::new(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a Logseq URL and report the new task identity if this call assigned a block id.
    pub fn source_link(&mut self, task: &Task) -> Result<(String, Option<SourceAssignment>)> {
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
        let Ok(edited) = self.graph.upsert_block_property(selector, "id", &uuid) else {
            return Ok(page());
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
            self.pages.clear();
            return Ok(tasks);
        }
        let mut reads = self.graph.reads(Freshness::LastScan);
        let pages = reads.pages()?;
        // The page's own revision is the cache's freshness token. A block's id cannot be one: an
        // edit to a neighbour leaves an unchanged block's id alone (logseq-graph ADR-0012), while
        // the ancestors and children a cached entry answers for it may have changed.
        let pages = pages.into_value();
        let revisions: HashMap<_, _> = pages
            .iter()
            .map(|page| (page.name().to_owned(), page.revision()))
            .collect();
        let journals: HashMap<_, _> = pages
            .into_iter()
            .filter_map(|page| Some((page.name().to_owned(), page.journal_date()?)))
            .collect();
        let mut tasks_by_page = HashMap::<String, (String, Vec<usize>)>::new();
        for (index, task) in tasks.iter_mut().enumerate() {
            if let Some(&day) = journals.get(task.page()) {
                task.journal_date =
                    NaiveDate::from_ymd_opt(day.year() as i32, day.month(), day.day());
            }
            let key = page_name_key(task.page());
            tasks_by_page
                .entry(key)
                .or_insert_with(|| (task.page().to_owned(), Vec::new()))
                .1
                .push(index);
        }
        self.pages
            .retain(|page, _| tasks_by_page.contains_key(page));
        let mut misses = Vec::new();
        for (key, (page, indices)) in tasks_by_page {
            let page_revision = revisions.get(&page).copied().flatten();
            if let Some(cached) = self.pages.get(&key)
                && cached.matches(page_revision, &tasks, &indices)
            {
                for index in indices {
                    let task = &mut tasks[index];
                    let preorder = task.block.preorder();
                    task.ancestors = cached.titles.get(&preorder).cloned().unwrap_or_default();
                    task.children = cached.children.get(&preorder).cloned().unwrap_or_default();
                    task.outline = cached.outlines.get(&preorder).cloned().unwrap_or_default();
                    task.fold.collapsed = cached.folds.get(&preorder).copied().unwrap_or_default();
                }
                continue;
            }
            self.pages.remove(&key);
            misses.push((key, page, indices, page_revision));
        }
        for (key, page, indices, page_revision) in misses {
            let positions: HashSet<_> = indices
                .iter()
                .map(|&index| tasks[index].block.preorder())
                .collect();
            let identities: HashMap<_, _> = indices
                .iter()
                .map(|&index| (tasks[index].block.preorder(), tasks[index].id().clone()))
                .collect();
            let snapshot = self
                .graph
                .page_snapshot(&page)?
                .into_value()
                .context("Task page disappeared")?;
            let blocks = self
                .graph
                .reads(Freshness::LastScan)
                .page_blocks(&page)?
                .into_value()
                .unwrap_or_default();
            let versions = self
                .graph
                .page_versions(&page)?
                .into_value()
                .context("Task page disappeared")?;
            anyhow::ensure!(snapshot.version() == versions.index(), TaskEditError::Stale);
            let mut pending: Vec<_> = snapshot.blocks().iter().collect();
            let mut folds = HashMap::new();
            while let Some(block) = pending.pop() {
                folds.insert(block.preorder(), block.collapsed());
                pending.extend(block.children());
            }
            let mut titles = HashMap::<u32, Arc<[String]>>::new();
            let mut children = HashMap::<u32, Arc<[ChildBullet]>>::new();
            let mut outlines = HashMap::<u32, Arc<[OutlineEntry]>>::new();
            let mut stack: Vec<(&str, u32)> = Vec::new();
            // Task blocks still open, innermost last: a block belongs to the nearest one, and a
            // nested task starts its own list instead of extending its ancestors'.
            let mut open: Vec<OpenTask> = Vec::new();
            for (index, block) in blocks.iter().enumerate() {
                let depth = block.depth();
                while open.last().is_some_and(|task| task.depth >= depth) {
                    if let Some(task) = open.pop() {
                        children.insert(task.preorder, Arc::from(task.lines));
                        outlines.insert(task.preorder, Arc::from(task.outline));
                    }
                }
                stack.truncate(depth as usize);
                let text = preview_text(block.text());
                if let Some(task) = open.last_mut()
                    && (text.is_some()
                        || blocks
                            .get(index + 1)
                            .is_some_and(|next| next.depth() > depth))
                {
                    task.outline.push(OutlineEntry {
                        fold: BlockFold::new(block.selector().clone(), folds[&block.preorder()]),
                        bullet: ChildBullet {
                            text: text.unwrap_or_default(),
                            level: depth - task.depth,
                        },
                        task: identities.get(&block.preorder()).cloned(),
                        block_id: block_reference(block.durable_id(), block.ephemeral_id()),
                        version: bullet_version(block.text()),
                        multiline: block_editable_text(block.text()).contains('\n'),
                    });
                }
                if positions.contains(&block.preorder()) {
                    if depth > 0 {
                        titles.insert(
                            block.preorder(),
                            stack
                                .iter()
                                .map(|(text, _)| parent_title(text).to_owned())
                                .collect(),
                        );
                    }
                    open.push(OpenTask {
                        preorder: block.preorder(),
                        depth,
                        lines: Vec::new(),
                        outline: Vec::new(),
                    });
                } else if let Some(task) = open.last_mut()
                    && let Some(text) = preview_text(block.text())
                {
                    task.lines.push(ChildBullet {
                        text,
                        level: depth - task.depth,
                    });
                }
                stack.push((block.text(), depth));
            }
            while let Some(task) = open.pop() {
                children.insert(task.preorder, Arc::from(task.lines));
                outlines.insert(task.preorder, Arc::from(task.outline));
            }
            for index in indices {
                let task = &mut tasks[index];
                let preorder = task.block.preorder();
                task.ancestors = titles.get(&preorder).cloned().unwrap_or_default();
                task.children = children.get(&preorder).cloned().unwrap_or_default();
                task.outline = outlines.get(&preorder).cloned().unwrap_or_default();
                task.fold.collapsed = folds.get(&preorder).copied().unwrap_or_default();
            }
            self.pages.insert(
                key,
                PageCache {
                    revision: page_revision,
                    titles,
                    children,
                    outlines,
                    folds,
                },
            );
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
            Change::FoldBlock(block, collapsed) => {
                self.graph.set_block_collapsed(&block.selector, collapsed)?;
                return Ok(None);
            }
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

/// The id and content version of a child appended by the MCP server.
#[derive(Clone, Debug)]
pub struct AppendResult {
    pub id: String,
    pub parent_id: String,
    pub version: String,
}

/// Full editable content and write version of a bullet addressed by durable id.
#[derive(Clone, Debug)]
pub struct BulletInfo {
    pub block_id: String,
    pub page: String,
    pub text: String,
    pub version: String,
    pub is_task: bool,
    pub multiline: bool,
}

/// One note bullet resolved from the id its block states.
struct BulletTarget {
    page: String,
    selector: BlockSelector,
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
    /// On a page, addressed by name.
    Page(&'a str),
    /// On a journal day, whose page name the graph decides.
    Journal(NaiveDate),
    /// Under an existing task, as its last child.
    Task(&'a str),
}

pub struct CreateResult {
    pub id: String,
    pub page: String,
    pub parent_id: Option<String>,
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
                    "version": bullet_version(block.text()),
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

    /// Read one bullet's full editable text and content version by its durable id.
    pub fn get_bullet(&mut self, block_id: &str) -> Result<BulletInfo> {
        let raw = block_id.strip_prefix("id:").unwrap_or(block_id);
        let id = BlockId::parse(raw).context(BulletEditError::NotFound)?;
        let _ = self.graph.reads(Freshness::CheckNow).pages()?;
        let resolved = self.graph.resolve_block_ref(&id)?;
        let revision = resolved.meta().revision();
        match resolved.into_value() {
            BlockRefResolution::Missing => Err(BulletEditError::NotFound.into()),
            BlockRefResolution::Ambiguous { pages } => {
                Err(BulletEditError::Ambiguous(pages).into())
            }
            BlockRefResolution::Found { page, block } => {
                let text = self
                    .current_snapshot_at(&page, block.selector(), Some(revision))?
                    .map(|snapshot| snapshot.root().text().to_owned())
                    .unwrap_or_else(|| block_editable_text(block.text()));
                let multiline = text.contains('\n');
                Ok(BulletInfo {
                    block_id: TaskId::durable(&id).to_string(),
                    page,
                    text,
                    version: bullet_version(block.text()),
                    is_task: is_indexed_task(block.text()),
                    multiline,
                })
            }
        }
    }

    /// Resolve the bullet a note tool addresses, refusing dead ids and tasks.
    ///
    /// Durable and ephemeral references are both accepted. Ephemeral references are deliberately
    /// short-lived: a missing one means the caller held an observation that no longer names a
    /// block, so it is reported as stale and the caller must list again.
    fn bullet_target(&mut self, block_id: &str) -> Result<BulletTarget> {
        let _ = self.graph.reads(Freshness::CheckNow).pages()?;
        if let Some(raw) = block_id.strip_prefix("ephemeral:") {
            let id = raw.parse::<EphemeralId>().context(BulletEditError::Stale)?;
            let selector = BlockSelector::Ephemeral(id);
            let block = self
                .graph
                .block(&selector)?
                .into_value()
                .context(BulletEditError::Stale)?;
            ensure!(!is_indexed_task(block.text()), BulletEditError::IsTask);
            return Ok(BulletTarget {
                page: block.page().to_owned(),
                selector,
            });
        }
        // Durable ids are Logseq's explicit `id::` references.
        let raw = block_id.strip_prefix("id:").unwrap_or(block_id);
        let id = BlockId::parse(raw).context(BulletEditError::NotFound)?;
        match self.graph.resolve_block_ref(&id)?.into_value() {
            BlockRefResolution::Missing => Err(BulletEditError::NotFound.into()),
            BlockRefResolution::Ambiguous { pages } => {
                Err(BulletEditError::Ambiguous(pages).into())
            }
            BlockRefResolution::Found { page, block } => {
                ensure!(!is_indexed_task(block.text()), BulletEditError::IsTask);
                Ok(BulletTarget {
                    page,
                    selector: block.selector().clone(),
                })
            }
        }
    }

    /// The snapshot a note write commits against, checked so a concurrent edit is refused.
    fn bullet_snapshot(
        &mut self,
        target: &BulletTarget,
        expected_version: &str,
    ) -> Result<(RootedSnapshot, Vec<u32>)> {
        let current = self
            .graph
            .reads(Freshness::LastScan)
            .block(&target.selector)?;
        let revision = current.meta().revision();
        let current = current.into_value().context(BulletEditError::Stale)?;
        // Check the raw indexed block, then pin the snapshot to that same index revision so a
        // concurrent index update from another instance cannot slip a newer file under this token.
        ensure!(!is_indexed_task(current.text()), BulletEditError::IsTask);
        ensure!(
            bullet_version(current.text()) == expected_version.trim(),
            BulletEditError::Stale
        );
        let snapshot = self
            .current_snapshot_at(&target.page, &target.selector, Some(revision))?
            .context(BulletEditError::Stale)?;
        let path = snapshot.root().child_path().to_vec();
        // The page's root block has no child path; unwrapping it would rewrite the page itself.
        ensure!(!path.is_empty(), BulletEditError::Stale);
        Ok((snapshot, path))
    }

    /// Replace the text of an existing note bullet, keeping its properties and children.
    ///
    /// Returns the bullet's new content version token.
    pub fn edit_bullet(
        &mut self,
        block_id: &str,
        expected_version: &str,
        text: &str,
    ) -> Result<(String, String)> {
        let text = text.trim();
        ensure!(is_valid_note_line(text), BulletEditError::InvalidText);
        let target = self.bullet_target(block_id)?;
        let (snapshot, path) = self.bullet_snapshot(&target, expected_version)?;
        // A note that spans lines has one version for the whole block but only its first line as
        // editable text, so an edit would drop the rest without saying so. Refuse it instead.
        ensure!(
            !snapshot.root().text().contains('\n'),
            BulletEditError::Multiline
        );
        // An edit keeps the block where it is, so its preorder is the address that survives the
        // write. A durable selector would survive too; an ephemeral one does not, because the edit
        // changes the block's own text.
        let preorder = snapshot.root().preorder();
        let page = snapshot.page().to_owned();
        self.graph.commit_page(&PageCommit::new(
            page.clone(),
            snapshot.version().clone(),
            vec![PageOperation::EditText {
                block: path,
                text: text.to_owned(),
            }],
        ))?;
        let blocks = self
            .graph
            .reads(Freshness::LastScan)
            .page_blocks(&page)?
            .into_value()
            .unwrap_or_default();
        let updated = blocks
            .iter()
            .find(|block| block.preorder() == preorder)
            .context(BulletEditError::Stale)?;
        // The edit changed the block's own text, so its ephemeral id is a new one: answering with
        // the reference the caller sent would hand back a handle that already expired.
        let reference = block_reference(updated.durable_id(), updated.ephemeral_id())
            .unwrap_or_else(|| block_id.to_owned());
        Ok((reference, bullet_version(updated.text())))
    }

    /// Delete a note bullet; its children move up into its place.
    ///
    /// Returns the name of the page that was modified.
    pub fn delete_bullet(&mut self, block_id: &str, expected_version: &str) -> Result<String> {
        let target = self.bullet_target(block_id)?;
        let (snapshot, path) = self.bullet_snapshot(&target, expected_version)?;
        self.graph.commit_page(&PageCommit::new(
            snapshot.page(),
            snapshot.version().clone(),
            vec![PageOperation::UnwrapBlock { block: path }],
        ))?;
        Ok(target.page)
    }

    /// Create one task on a page, on a journal day, or under an existing task.
    ///
    /// The page is created when the graph has no such page yet, and a journal day gets the graph's
    /// own journal file name rather than a guessed one. The new block carries `id::` and nothing
    /// else: the graph holds the task, not a record of who wrote it.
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
            });
        }
        let page = match parent {
            NewTaskParent::Page(name) => self.ensure_page(Some(name), None)?,
            NewTaskParent::Journal(date) => self.ensure_page(None, Some(date))?,
            NewTaskParent::Task(_) => unreachable!("handled above"),
        };
        self.graph.append_block(&page, &text)?;
        // The block exists from here on. A later failure must not read as "nothing happened", or a
        // retry adds the task a second time.
        let finish = |store: &mut Self| -> Result<String> {
            let blocks = store
                .graph
                .reads(Freshness::LastScan)
                .page_blocks(&page)?
                .into_value()
                .unwrap_or_default();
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
        };
        match finish(self) {
            Ok(id) => Ok(CreateResult {
                id,
                page,
                parent_id: None,
            }),
            Err(error) => Err(anyhow::Error::new(PartialCreate {
                page: page.clone(),
                error,
            })),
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
            .ok_or_else(|| anyhow::Error::new(BulletEditError::Stale))?;
        let parent_id = task.reference_id();
        let inserted = self
            .graph
            .insert_block(MoveTarget::LastChildOf(task.block.selector().clone()), text)?
            .into_value();
        let block = self
            .graph
            .reads(Freshness::LastScan)
            .block(&inserted)?
            .into_value()
            .context("The inserted block is not on its page after the write")?;
        let ephemeral = inserted
            .ephemeral_id()
            .context("The inserted block was not minted an identity")?;
        Ok(AppendResult {
            id: format!("ephemeral:{ephemeral}"),
            parent_id,
            version: bullet_version(block.text()),
        })
    }
}

/// The editable text of a raw block (without Logseq property lines).
fn block_editable_text(text: &str) -> String {
    editable_facts(text)
        .blocks()
        .first()
        .map(|block| block.editable_text())
        .unwrap_or_default()
}

/// Whether `logseq-graph` indexes this raw block text as a task.
fn is_indexed_task(text: &str) -> bool {
    editable_facts(text)
        .blocks()
        .first()
        .is_some_and(|block| block.task_marker().is_some())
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

/// The reference a caller uses to name a block: its durable `id::` when it states one, else its
/// projection-scoped ephemeral id.
///
/// Both spellings are what the MCP surface documents; a block with neither has no identity to hand
/// out, which only happens for a view read outside a projection.
fn block_reference(durable: Option<&BlockId>, ephemeral: Option<&EphemeralId>) -> Option<String> {
    match (durable, ephemeral) {
        (Some(id), _) => Some(TaskId::durable(id).to_string()),
        (None, Some(id)) => Some(format!("ephemeral:{}", id.as_str())),
        (None, None) => None,
    }
}
