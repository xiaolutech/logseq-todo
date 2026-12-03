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
/// answers the same identity marker, so a rewrite that moves a block is never mistaken for a cache
/// hit.
struct PageCache {
    revision_marker: Option<EphemeralId>,
    revision: u64,
    titles: HashMap<u32, Arc<[String]>>,
    children: HashMap<u32, Arc<[ChildBullet]>>,
    outlines: HashMap<u32, Arc<[OutlineEntry]>>,
    folds: HashMap<u32, bool>,
}

impl PageCache {
    fn matches(
        &self,
        marker: Option<&EphemeralId>,
        revision: u64,
        tasks: &[Task],
        indices: &[usize],
    ) -> bool {
        let same_page = match (self.revision_marker.as_ref(), marker) {
            (Some(cached), Some(current)) => cached == current,
            (None, None) => self.revision == revision,
            _ => false,
        };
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
        let revision = pages.meta().revision();
        let journals: HashMap<_, _> = pages
            .into_value()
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
            // Logseq Graph replaces a page's ephemeral selectors when its source bytes change,
            // including parent-only rewrites. Durable IDs alone cannot validate this cache, so a
            // page with no ephemeral block falls back to the graph revision it was read at.
            let revision_marker = indices
                .iter()
                .find_map(|&index| tasks[index].block.selector().ephemeral_id())
                .cloned();
            if let Some(cached) = self.pages.get(&key)
                && cached.matches(revision_marker.as_ref(), revision, &tasks, &indices)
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
            misses.push((key, page, indices, revision_marker));
        }
        for (key, page, indices, revision_marker) in misses {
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
                        block_id: block.durable_id().map(|id| TaskId::durable(id).to_string()),
                        version: bullet_version(block.text()),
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
                    revision_marker,
                    revision,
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
        let versions = self.graph.page_versions(page)?.into_value();
        let snapshot = self.graph.block_snapshot(selector)?.into_value();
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
        op_id: Option<&str>,
        today: NaiveDate,
    ) -> Result<AppendResult> {
        ensure!(
            !text.contains(['\n', '\r']) && !text.trim().is_empty(),
            "Progress must be one nonempty line"
        );
        let facts = editable_facts(text);
        ensure!(
            facts.blocks().len() == 1
                && facts.blocks()[0].task_marker().is_none()
                && !facts.blocks()[0].editable_text().trim().is_empty(),
            "Progress must be a note, not a task or property"
        );
        let op_id = op_id.map(str::trim);
        ensure!(
            op_id.is_none_or(|op| !op.is_empty() && !op.contains(['\n', '\r'])),
            "Operation key must be one nonempty line"
        );
        let resolved = self.resolve_id(task_id);
        self.insert_under_task(&resolved, text, op_id, today, false)
    }

    /// Resolve the bullet a note tool addresses, refusing dead ids and tasks.
    ///
    /// The scan is forced first: a note tool acts on the bullet the caller just read, so a cached
    /// index would let a stale id address whatever moved into its place.
    fn bullet_target(&mut self, block_id: &str) -> Result<BulletTarget> {
        // The tools hand out `id:`-prefixed ids; the graph addresses blocks by the bare UUID.
        let raw = block_id.strip_prefix("id:").unwrap_or(block_id);
        let id = BlockId::parse(raw).context(BulletEditError::NotFound)?;
        let _ = self.graph.reads(Freshness::CheckNow).pages()?;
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
            .block(&target.selector)?
            .into_value()
            .context(BulletEditError::Stale)?;
        // Re-check on the indexed block and verify the file still matches the index revision.
        ensure!(!is_indexed_task(current.text()), BulletEditError::IsTask);
        ensure!(
            bullet_version(current.text()) == expected_version.trim(),
            BulletEditError::Stale
        );
        let snapshot = self
            .current_snapshot(&target.page, &target.selector)?
            .context(BulletEditError::Stale)?;
        ensure!(
            !is_indexed_task(snapshot.root().text()),
            BulletEditError::IsTask
        );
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
    ) -> Result<String> {
        let text = text.trim();
        ensure!(is_valid_note_line(text), BulletEditError::InvalidText);
        let target = self.bullet_target(block_id)?;
        let (snapshot, path) = self.bullet_snapshot(&target, expected_version)?;
        self.graph.commit_page(&PageCommit::new(
            snapshot.page(),
            snapshot.version().clone(),
            vec![PageOperation::EditText {
                block: path,
                text: text.to_owned(),
            }],
        ))?;
        let updated = self
            .graph
            .reads(Freshness::LastScan)
            .block(&target.selector)?
            .into_value()
            .context(BulletEditError::Stale)?;
        Ok(bullet_version(updated.text()))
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
    /// own journal file name rather than a guessed one. The new block always carries `id::` and
    /// `source:: agent`, plus `op::` when the caller supplies a key, so a retried call can be
    /// recognised instead of duplicated.
    pub fn create_task(
        &mut self,
        parent: NewTaskParent<'_>,
        title: &str,
        marker: TaskMarker,
        op_id: Option<&str>,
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
        let op_id = op_id.map(str::trim);
        ensure!(
            op_id.is_none_or(|op| !op.is_empty() && !op.contains(['\n', '\r'])),
            "Operation key must be one nonempty line"
        );
        if let NewTaskParent::Task(id) = parent {
            let resolved = self.resolve_id(id);
            let insert = self.insert_under_task(&resolved, &text, op_id, today, true)?;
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
        if let Some(op) = op_id
            && let Some(id) = self.page_block_with_op(&page, op)?
        {
            return Ok(CreateResult {
                id,
                page,
                parent_id: None,
            });
        }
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
            let ensured = store.graph.ensure_block_id(last.selector())?.into_value();
            let durable = ensured.block.selector().clone();
            store
                .graph
                .upsert_block_property(&durable, "source", "agent")?;
            if let Some(op) = op_id {
                store.graph.upsert_block_property(&durable, "op", op)?;
            }
            Ok(TaskId::durable(&ensured.id).to_string())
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

    /// The block on `page` that already carries `op:: op`, if the caller retried a create.
    fn page_block_with_op(&mut self, page: &str, op: &str) -> Result<Option<String>> {
        let blocks = self
            .graph
            .reads(Freshness::LastScan)
            .page_blocks(page)?
            .into_value()
            .unwrap_or_default();
        let marker = format!("op:: {op}");
        for block in &blocks {
            // A progress note can carry the same key; only a task the caller asked for counts.
            if block.parent_preorder().is_some()
                || !is_task_content(block.text())
                || !block.text().lines().any(|line| line.trim() == marker)
            {
                continue;
            }
            let id = match block.durable_id() {
                Some(id) => id.clone(),
                None => {
                    self.graph
                        .ensure_block_id(block.selector())?
                        .into_value()
                        .id
                }
            };
            return Ok(Some(TaskId::durable(&id).to_string()));
        }
        Ok(None)
    }

    /// Append one child block under a task.
    ///
    /// `only_tasks` decides what an `op::` match is allowed to be: a task created here, or a note
    /// appended by the progress tool. Without it, a note with the same key would answer a request
    /// to create a task and no task would be written.
    fn insert_under_task(
        &mut self,
        task_id: &str,
        text: &str,
        op_id: Option<&str>,
        today: NaiveDate,
        only_tasks: bool,
    ) -> Result<AppendResult> {
        let tasks = self.list(today, false)?;
        let task = tasks
            .iter()
            .find(|task| task.reference_id() == task_id)
            .context("Task reference expired; list tasks again")?;
        let (selector, parent_id) = match task.block.selector().durable_id() {
            Some(id) => (BlockSelector::Durable(id.clone()), task.id().to_string()),
            None => {
                let ensured = self
                    .graph
                    .ensure_block_id(task.block.selector())?
                    .into_value();
                let parent_id = TaskId::durable(&ensured.id).to_string();
                self.id_remap.insert(task.reference_id(), parent_id.clone());
                (ensured.block.selector().clone(), parent_id)
            }
        };
        if let Some(op) = op_id {
            let snapshot = self
                .graph
                .block_snapshot(&selector)?
                .into_value()
                .context("Task block is missing")?;
            let parent = snapshot.root().preorder();
            let blocks = self
                .graph
                .reads(Freshness::LastScan)
                .page_blocks(task.page())?
                .into_value()
                .unwrap_or_default();
            for block in blocks
                .iter()
                .filter(|block| block.parent_preorder() == Some(parent))
            {
                if is_task_content(block.text()) != only_tasks {
                    continue;
                }
                let marker = format!("op:: {op}");
                if block.text().lines().any(|line| line.trim() == marker) {
                    let (id, text) = match block.durable_id() {
                        Some(id) => (id.clone(), block.text().to_owned()),
                        None => {
                            let ensured =
                                self.graph.ensure_block_id(block.selector())?.into_value();
                            (ensured.id, ensured.block.text().to_owned())
                        }
                    };
                    return Ok(AppendResult {
                        id: TaskId::durable(&id).to_string(),
                        parent_id,
                        version: bullet_version(&text),
                    });
                }
            }
        }
        let inserted = self
            .graph
            .insert_block(MoveTarget::LastChildOf(selector), text)?
            .into_value();
        let ensured = self.graph.ensure_block_id(&inserted)?.into_value();
        // The insert's ephemeral selector names bytes from before `id::` was added; the durable
        // selector from the identity write names the block after it.
        let durable = ensured.block.selector().clone();
        self.graph
            .upsert_block_property(&durable, "source", "agent")?;
        if let Some(op) = op_id {
            self.graph.upsert_block_property(&durable, "op", op)?;
        }
        let stored = self
            .graph
            .reads(Freshness::LastScan)
            .block(&durable)?
            .into_value()
            .context("Appended block is missing")?;
        Ok(AppendResult {
            id: TaskId::durable(&ensured.id).to_string(),
            parent_id,
            version: bullet_version(stored.text()),
        })
    }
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

/// Whether a stored block is a task, judged on its content alone.
///
/// The `id::`, `source::` and `op::` lines the app adds after a write are not content: read with
/// them, a marker-only note such as `DONE` would look like a task.
fn is_task_content(text: &str) -> bool {
    let facts = editable_facts(text);
    let Some(block) = facts.blocks().first() else {
        return false;
    };
    let content = block.editable_text();
    editable_facts(&content)
        .blocks()
        .first()
        .is_some_and(|block| block.task_marker().is_some())
}

#[cfg(test)]
mod tests;
