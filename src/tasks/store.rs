use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, NaiveDate};
use logseq_graph::domain::{
    EphemeralId, JournalDate, PageCommit, PageOperation, QueryContext, QueryOutcome,
    RootedSnapshot, TaskEdit, TaskMarker,
};
use logseq_graph::engine::{Freshness, Graph, OpenOptions};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use uuid::Uuid;

use super::change::{Change, SourceAssignment, StatusUndo, TaskEditError};
use super::task::{Task, TaskId, editable_facts, editable_parts, parent_title};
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
    ancestry: HashMap<String, PageAncestry>,
}

struct PageAncestry {
    revision_marker: EphemeralId,
    titles: HashMap<u32, Arc<[String]>>,
}

impl TaskStore {
    pub fn open(path: &Path) -> Result<Self> {
        let root = path
            .canonicalize()
            .with_context(|| format!("Cannot open {}", path.display()))?;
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
        let root = root
            .canonicalize()
            .with_context(|| format!("Cannot open {}", root.display()))?;
        Self::open_index(root, index)
    }

    fn open_index(root: PathBuf, index: &Path) -> Result<Self> {
        let graph = Graph::open(OpenOptions::new(&root, index))?;
        Ok(Self {
            graph,
            root,
            ancestry: HashMap::new(),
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
        // The property writer can split multiline content, which the text editor then refuses.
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
            self.ancestry.clear();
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
        self.ancestry.retain(|page, _| nested.contains_key(page));
        let mut misses = Vec::new();
        for (page, indices) in nested {
            // Logseq Graph replaces a page's ephemeral selectors when its source bytes change,
            // including parent-only rewrites. Durable IDs alone cannot validate this cache.
            let revision_marker = indices
                .iter()
                .find_map(|&index| tasks[index].block.selector().ephemeral_id())
                .cloned();
            if let Some(cached) = self.ancestry.get(&page)
                && revision_marker.as_ref() == Some(&cached.revision_marker)
                && indices
                    .iter()
                    .all(|&index| cached.titles.contains_key(&tasks[index].block.preorder()))
            {
                for index in indices {
                    let task = &mut tasks[index];
                    task.ancestors = cached.titles[&task.block.preorder()].clone();
                }
                continue;
            }
            self.ancestry.remove(&page);
            misses.push((page, indices, revision_marker));
        }
        if !misses.is_empty() {
            let blocks: Vec<_> = misses
                .iter()
                .flat_map(|(_, indices, _)| indices)
                .map(|&index| {
                    let task = &tasks[index];
                    (task.page(), task.block.preorder(), task.block.selector())
                })
                .collect();
            let mut paths = reads
                .block_ancestor_texts(&blocks)?
                .into_value()
                .into_iter();
            for (page, indices, revision_marker) in misses {
                let mut titles = HashMap::new();
                for (index, path) in indices.into_iter().zip(paths.by_ref()) {
                    let task = &mut tasks[index];
                    task.ancestors = path
                        .into_iter()
                        .map(|text| parent_title(&text).to_owned())
                        .collect();
                    if revision_marker.is_some() {
                        titles.insert(task.block.preorder(), task.ancestors.clone());
                    }
                }
                if let Some(revision_marker) = revision_marker {
                    self.ancestry.insert(
                        page,
                        PageAncestry {
                            revision_marker,
                            titles,
                        },
                    );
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
mod tests;
