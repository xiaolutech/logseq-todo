//! The graph session: the store, its watcher and the single work queue that edits it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::NaiveDate;
use gpui::{Context, Window};
use logseq_graph::engine::WriteError;
use logseq_todo::mcp;
use logseq_todo::tasks::{
    Card, Change, Horizon, SourceAssignment, StatusUndo, Task, TaskEditError, TaskId, TaskStore,
    View, stale_page, write_error,
};

use super::{TodoApp, activity::Activity, cards::CardScope, command, command::Command, watch};

/// Where the app goes once the open editor's draft has been written and the queue has drained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Leave {
    /// Leave the app: the menu's Quit or a native window close.
    Quit,
    /// Open another graph.
    Open(PathBuf),
    /// Restart into the installed update.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Restart,
}

impl TodoApp {
    /// Whether any work is queued or running; every disabled control and loading line reads this.
    #[cfg(test)]
    pub(super) fn busy_for_test(&self) -> bool {
        self.busy()
    }

    pub(super) fn busy(&self) -> bool {
        self.in_flight || !self.pending.is_empty()
    }

    /// Whether a graph has been read. The worker holds the store while it runs, so `store` answers
    /// this only between commands; `root` is set once the first read succeeds and is never taken.
    pub(super) fn graph_open(&self) -> bool {
        self.root.is_some()
    }

    /// Whether leaving now would drop something: a held recovered draft only the clipboard can
    /// keep, work still queued or running, or the open Zoom's uncommitted draft.
    pub(super) fn has_unsaved_work(&self, cx: &Context<Self>) -> bool {
        !self.recovered_drafts.is_empty()
            || self.busy()
            || self.drafts_waiting(None)
            || self.editor.as_ref().is_some_and(|editor| {
                editor.block.is_some()
                    || (!self.editor_has_pending_title_sync(cx)
                        && self.task_index(&editor.task).is_some_and(|index| {
                            editor.input.read(cx).value().trim()
                                != self.tasks[index].editable_text()
                        }))
            })
    }

    /// Ask to leave the current graph or the app, writing the open Zoom before going.
    ///
    /// Nothing is torn down here: the request waits on [`Self::leave`] until [`Self::pump`] has
    /// drained the queue and the last draft has landed. A held recovered draft can only be kept
    /// by copying or dismissing it, so the request is refused and the draft stays on screen.
    /// Returns whether the leave was accepted.
    pub(super) fn request_leave(&mut self, leave: Leave, cx: &mut Context<Self>) -> bool {
        if !self.recovered_drafts.is_empty() {
            if self.surface.take().is_some() {
                cx.notify();
            }
            return false;
        }
        if self.leave.is_some() {
            return false;
        }
        self.close_block(cx);
        self.leave = Some(leave);
        self.pump(cx);
        true
    }

    /// Carry out the pending leave once the queue is empty: save any newer title draft first.
    fn settle_leave(&mut self, cx: &mut Context<Self>) {
        let Some(leave) = self.leave.clone() else {
            return;
        };
        if !self.recovered_drafts.is_empty() {
            self.leave = None;
            cx.notify();
            return;
        }
        // The Zoom stays live while the leave waits, so an outline block can be opened and typed
        // into after the leave was asked for; typing queues nothing until `close_block` commits
        // it. Commit it now and wait for the write before leaving, or the text would be dropped.
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.block.is_some())
        {
            self.close_block(cx);
            if self.busy() {
                return;
            }
        }
        // A write queued when the leave was asked for may have landed already, leaving a newer
        // draft in the field. A title an external refresh changed is not ours to write back.
        if !self.editor_has_pending_title_sync(cx) && self.save_editor(true, cx) {
            return;
        }
        self.leave = None;
        match leave {
            Leave::Quit => {
                #[cfg(test)]
                {
                    self.quit_completed = true;
                }
                cx.quit();
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Leave::Restart => self.launch_update_restart(cx),
            Leave::Open(path) => {
                // Switching graphs resyncs the search placeholder, which needs a window; the next
                // frame opens the graph instead of acting on a context this completion lacks.
                self.open_graph_after_save = Some(path);
                cx.notify();
            }
        }
    }

    /// The native window is about to close: allow it when there is nothing to write, otherwise
    /// write first and quit through the same leave path once the write lands.
    pub(super) fn should_close_window(&mut self, cx: &mut Context<Self>) -> bool {
        if self.leave.is_some() || self.has_unsaved_work(cx) {
            if self.leave.is_none() {
                self.request_leave(Leave::Quit, cx);
            }
            return false;
        }
        true
    }

    /// Queues one command and lets the worker take it if it is idle.
    ///
    /// Returns whether the command is queued; one issued for the previous graph while an open is
    /// pending is discarded.
    pub(super) fn enqueue(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let queued = command::enqueue(&mut self.pending, command);
        self.pump(cx);
        cx.notify();
        queued
    }

    /// Runs exactly one command at a time against the store.
    ///
    /// Each command takes the store and its completion pumps the next, so two commands can never
    /// touch the store at once and queued work is never dropped.
    pub(super) fn pump(&mut self, cx: &mut Context<Self>) {
        while !self.in_flight {
            let Some(command) = self.pending.pop_front() else {
                if self.leave.is_some() {
                    self.settle_leave(cx);
                }
                return;
            };
            match command {
                Command::Open(path) => {
                    self.in_flight = true;
                    self.spawn_open(path, cx);
                }
                Command::Edit { id, change } => {
                    let Some(index) = self.task_index(&id) else {
                        // The task is gone: a refresh removed it, or a title edit rewrote an
                        // idless task's id. Its block draft reopens instead of waiting forever.
                        if let Some(write) = super::outliner::Queued::of(&change) {
                            self.settle_block(&id, &write, true, cx);
                            if let Some(editor) = &mut self.editor {
                                editor.after_save = None;
                            }
                            // The draft did not land and is back on screen: do not leave it behind.
                            self.leave = None;
                        }
                        continue;
                    };
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    let target = self.tasks[index].clone();
                    self.in_flight = true;
                    self.next_edit += 1;
                    let edit = self.next_edit;
                    self.spawn_edit(store, target, change, edit, cx);
                }
                Command::Jump(id) => {
                    let Some(index) = self.task_index(&id) else {
                        continue;
                    };
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    self.spawn_jump(store, self.tasks[index].clone(), cx);
                }
                Command::Refresh(changes) => {
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    self.spawn_refresh(store, changes, cx);
                }
                Command::SetWorkflow(workflow) => {
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    let generation = self.graph_generation;
                    let operation = cx.background_executor().spawn(async move {
                        let result = store.set_preferred_workflow(workflow.into());
                        (store, result)
                    });
                    Self::finish_worker(
                        operation,
                        false,
                        move |app, result, _| {
                            if generation == app.graph_generation {
                                match result {
                                    Ok(()) => app.workflow = workflow,
                                    Err(error) => {
                                        app.error =
                                            Some(app.locale.error("error-save-workflow", error))
                                    }
                                }
                            }
                        },
                        cx,
                    );
                }
                Command::LoadCards if self.config.cards_enabled => {
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    // A deck read feeds the list, not a review's queue, so it names no session.
                    let scope = CardScope {
                        generation: self.graph_generation,
                        session: None,
                    };
                    self.spawn_cards(store, None, scope, cx);
                }
                Command::ReviewCard { card, score, scope } if self.config.cards_enabled => {
                    let Some(store) = self.store.take() else {
                        continue;
                    };
                    self.in_flight = true;
                    self.spawn_cards(store, Some((card, score)), scope, cx);
                }
                Command::LoadCards | Command::ReviewCard { .. } => {}
                Command::Mcp { request, reply } => match &request.kind {
                    mcp::RequestKind::Call { .. } => {
                        let Some(store) = self.store.take() else {
                            let _ = reply.try_send(mcp::no_graph(&request.id));
                            continue;
                        };
                        let tasks = self.tasks.clone();
                        let today = (self.clock)().date_naive();
                        let horizon = self.horizon();
                        self.in_flight = true;
                        let envelope = mcp::Envelope { request, reply };
                        self.spawn_mcp(store, tasks, today, horizon, envelope, cx);
                    }
                    _ => {
                        let _ = reply.try_send(mcp::direct_response(&request));
                    }
                },
            }
        }
    }

    fn spawn_mcp(
        &mut self,
        mut store: TaskStore,
        tasks: Vec<Task>,
        today: NaiveDate,
        horizon: Horizon,
        envelope: mcp::Envelope,
        cx: &mut Context<Self>,
    ) {
        let mcp::Envelope { request, reply } = envelope;
        let id = request.id.clone();
        let pending_undo = self.undo.as_ref().map(|undo| undo.undo.clone());
        let operation = cx.background_executor().spawn(async move {
            let response = match request.kind {
                mcp::RequestKind::Call { name, arguments } => {
                    let result =
                        mcp::execute_result(&mut store, &tasks, today, horizon, &name, &arguments);
                    mcp::success(&id, result).to_string()
                }
                _ => mcp::direct_response(&request),
            };
            // The watcher cannot see an index update from our own write as a file change, so the
            // list has to be refreshed here or tool calls would keep answering stale ids.
            let refreshed = store.list(today, false);
            let undo_current = pending_undo
                .as_ref()
                .is_none_or(|undo| store.status_undo_is_current(undo));
            (store, response, refreshed, undo_current)
        });
        cx.spawn(async move |this, cx| {
            let (store, response, refreshed, undo_current) = operation.await;
            let _ = reply.send(response).await;
            this.update(cx, |app, cx| {
                app.restore_store(store);
                if !undo_current {
                    app.undo = None;
                }
                match refreshed {
                    Ok(tasks) => app.apply_mcp_tasks(tasks, cx),
                    Err(error) => {
                        logseq_todo::telemetry::error(
                            "refresh-failed",
                            "could not refresh tasks after MCP call",
                            Some(&format!("{error:#}")),
                        );
                        app.error = Some(app.locale.error("error-refresh", error));
                    }
                }
                app.pump(cx);
                app.refresh_day(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn restore_store(&mut self, store: TaskStore) {
        self.in_flight = false;
        self.skipped_pages = store.skipped_pages().map(Path::to_owned).collect();
        self.store = Some(store);
    }

    fn finish_worker<T: 'static>(
        operation: gpui::Task<(TaskStore, T)>,
        refresh_day: bool,
        apply: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let (store, result) = operation.await;
            this.update(cx, |app, cx| {
                app.restore_store(store);
                apply(app, result, cx);
                app.pump(cx);
                if refresh_day {
                    app.refresh_day(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Progress notes and deleted bullets preserve task order, but can shift later positional
    /// identities on the affected page.
    fn apply_mcp_tasks(&mut self, tasks: Vec<Task>, cx: &mut Context<Self>) {
        let mut before: Vec<_> = self.tasks.iter().collect();
        let mut after: Vec<_> = tasks.iter().collect();
        for ordered in [&mut before, &mut after] {
            ordered.sort_unstable_by(|a, b| {
                a.page()
                    .cmp(b.page())
                    .then(a.block_position().cmp(&b.block_position()))
            });
        }
        if before.len() != after.len()
            || before.iter().zip(&after).any(|(before, after)| {
                before.page() != after.page()
                    || before.block_position() > after.block_position()
                    || before.status != after.status
                    || before.editable_text() != after.editable_text()
            })
        {
            self.apply_external(tasks, cx);
            return;
        }
        let changes: Vec<_> = before
            .into_iter()
            .zip(after)
            .filter(|(before, after)| before.id() != after.id())
            .map(|(before, after)| (before.clone(), after.clone()))
            .collect();
        if let Err(error) = self.activity.migrate(&changes) {
            self.error = Some(self.locale.error("error-record-activity", error));
        }
        let remap: HashMap<_, _> = changes
            .iter()
            .map(|(before, after)| (before.id(), after))
            .collect();
        let remap_id = |id: &mut TaskId| {
            if let Some(after) = remap.get(id) {
                *id = after.id().clone();
            }
        };
        if let Some(id) = &mut self.selected {
            remap_id(id);
        }
        if let Some((id, _)) = &mut self.row_picker {
            remap_id(id);
        }
        if let Some(editor) = &mut self.editor {
            remap_id(&mut editor.task);
        }
        for draft in &mut self.recovered_drafts {
            remap_id(&mut draft.task);
        }
        self.list_expansion = std::mem::take(&mut self.list_expansion)
            .into_iter()
            .map(|(mut id, expanded)| {
                remap_id(&mut id);
                (id, expanded)
            })
            .collect();
        for (_, task) in &mut self.completed {
            if let Some(after) = remap.get(task.id()) {
                *task = (*after).clone();
            }
        }
        if !changes.is_empty() {
            self.motions.clear();
        }
        if let Some(id) = &mut self.open_after_save {
            remap_id(id);
        }
        for command in &mut self.pending {
            if let Command::Edit { id, .. } | Command::Jump(id) = command {
                remap_id(id);
            }
        }
        self.tasks = tasks;
        self.reconcile_row_picker();
    }

    fn spawn_open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let today = (self.clock)().date_naive();
        let start_watch = self.watch;
        let operation = cx.background_executor().spawn(async move {
            let path = dunce::canonicalize(path)?;
            let watcher = start_watch(&path);
            let mut store = TaskStore::open(&path)?;
            let tasks = store.list(today, false)?;
            let activity = Activity::open(store.root());
            let workflow = store.preferred_workflow();
            Ok::<_, anyhow::Error>((store, tasks, activity, watcher, workflow))
        });
        cx.spawn(async move |this, cx| {
            let result = operation.await;
            this.update(cx, |app, cx| {
                app.in_flight = false;
                app.opening = None;
                match result {
                    Ok((store, tasks, activity, watcher, workflow)) => {
                        let root = store.root().to_owned();
                        logseq_todo::telemetry::set_graph_root(Some(&root));
                        logseq_todo::telemetry::note("graph-opened", "graph opened");
                        app.install_watcher(root, watcher, cx);
                        // Tests open throwaway graphs; remembering one would point the next
                        // launch at a directory the test deletes.
                        if !cfg!(test)
                            && let Err(error) = crate::last_graph::save(store.root())
                        {
                            app.error = Some(app.locale.error("error-save-last-graph", error));
                        }
                        app.root = Some(store.root().to_owned());
                        app.skipped_pages = store.skipped_pages().map(Path::to_owned).collect();
                        app.store = Some(store);
                        app.workflow = Default::default();
                        app.apply_workflow(workflow);
                        if app.config.cards_enabled && app.leave.is_none() {
                            command::enqueue(&mut app.pending, Command::LoadCards);
                        }
                        app.tasks = tasks;
                        app.view = View::Today;
                        app.motions.clear();
                        app.open_after_save = None;
                        app.undo = None;
                        app.completed.clear();
                        app.activity = activity.unwrap_or_else(|error| {
                            app.error = Some(app.locale.error("error-load-activity", error));
                            Activity::default()
                        });
                    }
                    Err(error) => {
                        logseq_todo::telemetry::error(
                            "graph-open-failed",
                            "could not open graph",
                            Some(&format!("{error:#}")),
                        );
                        app.error = Some(app.locale.error("error-open-graph", error));
                    }
                }
                app.pump(cx);
                app.refresh_day(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Installs the watcher for the open graph, or records why it could not start.
    ///
    /// A watcher failure lives in `watch_failure`, not `error`: a manual refresh clears a
    /// transient error, but only a newly installed watcher proves external changes sync again.
    pub(super) fn install_watcher(
        &mut self,
        root: PathBuf,
        watcher: notify::Result<(watch::Watch, watch::Events)>,
        cx: &mut Context<Self>,
    ) {
        match watcher {
            Ok((watcher, events)) => {
                self.watcher = Some((watcher, watch::listen(root, events, cx)));
                self.watch_failure = None;
                logseq_todo::telemetry::note("watcher-started", "file watcher started");
            }
            Err(error) => {
                logseq_todo::telemetry::error(
                    "watcher-start-failed",
                    "could not watch graph files",
                    Some(&format!("{error:#}")),
                );
                self.watcher = None;
                self.watch_failure = Some(self.locale.error("error-watch-graph", error));
            }
        }
    }

    /// Re-arms the file watcher for the open graph and reloads the graph in full.
    ///
    /// Starting a watcher can block while the platform registers every directory under the root
    /// (inotify walks the tree), so the starter runs on the background executor like `spawn_open`,
    /// and never on the UI thread. Its result is installed only if the same graph is still open:
    /// a reader can switch graphs while the watcher is being created, and a watcher for the
    /// previous graph must never be installed over the new one.
    ///
    /// The reload is queued as usual and starts even when the watcher still cannot start, so the
    /// click always brings the list up to date; the persistent notice stays until a watcher is
    /// actually installed.
    pub(super) fn reconnect_watcher(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone().filter(|_| self.opening.is_none()) else {
            return;
        };
        logseq_todo::telemetry::note("watcher-reconnect-requested", "watcher reconnect requested");
        let generation = self.graph_generation;
        let start_watch = self.watch;
        let operation = cx.background_executor().spawn(async move {
            let watcher = start_watch(&root);
            (root, watcher)
        });
        cx.spawn(async move |this, cx| {
            let (root, watcher) = operation.await;
            this.update(cx, |app, cx| {
                if app.install_watcher_if_current(generation, root, watcher, cx) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        self.refresh_all("watcher-reconnect", cx);
    }

    /// Installs a watcher that was started for `root` at `generation`, if that is still the open
    /// graph, and queues the full reload that follows a reconnect.
    ///
    /// Returns whether the watcher was accepted. A result for a graph the reader has since left is
    /// dropped: installing it would watch the old graph and clear or overwrite the new graph's
    /// health.
    pub(super) fn install_watcher_if_current(
        &mut self,
        generation: u64,
        root: PathBuf,
        watcher: notify::Result<(watch::Watch, watch::Events)>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.graph_generation != generation || self.root.as_ref() != Some(&root) {
            return false;
        }
        self.install_watcher(root, watcher, cx);
        self.refresh_all("watcher-reconnected", cx);
        true
    }

    /// Queues an edit of the task at `index`, or a full refresh when no change is given.
    pub(super) fn update_graph(&mut self, change: Option<(usize, Change)>, cx: &mut Context<Self>) {
        match change {
            Some((index, change)) => {
                if let Some(task) = self.tasks.get(index) {
                    self.queue_edit(task.id().clone(), change, cx);
                }
            }
            None => self.refresh_all("manual-refresh", cx),
        }
    }

    /// Queue a whole-graph refresh with a diagnostic reason.
    pub(super) fn refresh_all(&mut self, reason: &'static str, cx: &mut Context<Self>) {
        let changes = watch::FileChanges::full(reason);
        self.log_refresh(&changes);
        if self.enqueue(Command::Refresh(changes), cx) {
            self.error = None;
        }
    }

    fn log_refresh(&self, changes: &watch::FileChanges) {
        let reasons = if changes.reasons.is_empty() {
            "unspecified".to_owned()
        } else {
            changes
                .reasons
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        };
        let detail = format!(
            "full={} pages={} reasons={}{}",
            changes.full,
            changes.paths.len(),
            reasons,
            if changes.errors.is_empty() {
                String::new()
            } else {
                format!(" errors={}", changes.errors.join(" | "))
            }
        );
        if changes.errors.is_empty() && !changes.full {
            logseq_todo::telemetry::note("refresh-partial", &detail);
        } else if changes.errors.is_empty() {
            logseq_todo::telemetry::event(
                "refresh",
                sentry::Level::Info,
                "refresh scheduled",
                Some(&detail),
            );
        } else {
            logseq_todo::telemetry::warning(
                "refresh",
                "refresh scheduled after watcher error",
                Some(&detail),
            );
        }
    }

    pub(super) fn queue_edit(&mut self, id: TaskId, change: Change, cx: &mut Context<Self>) {
        if self.enqueue(Command::Edit { id, change }, cx) {
            self.error = None;
        }
    }

    pub(super) fn jump_to_source(&mut self, id: TaskId, cx: &mut Context<Self>) {
        // A seeded title is a held draft: jumping to the task's source does not write it.
        if self.editor.as_ref().is_some_and(|editor| editor.task == id) {
            self.save_editor(false, cx);
        }
        if self.enqueue(Command::Jump(id), cx) {
            self.error = None;
        }
    }

    fn spawn_jump(&mut self, mut store: TaskStore, target: Task, cx: &mut Context<Self>) {
        let today = (self.clock)().date_naive();
        let generation = self.graph_generation;
        let operation = cx.background_executor().spawn(async move {
            let result = store.source_link(&target).map(|(url, assignment)| {
                let tasks = assignment
                    .map(|assignment| store.list(today, false).map(|tasks| (assignment, tasks)));
                (url, tasks)
            });
            let refreshed = if matches!(
                result.as_ref().err().and_then(write_error),
                Some(WriteError::OverwrittenAfterWrite { .. })
            ) {
                store.list(today, true).ok()
            } else {
                None
            };
            (store, (target, result, refreshed))
        });
        Self::finish_worker(
            operation,
            true,
            move |app, (target, result, refreshed), cx| {
                match result {
                    Ok((url, tasks)) => {
                        let assigned_id = tasks.is_some();
                        match tasks {
                            Some(Ok((assignment, tasks))) => {
                                app.apply_jump(&target, &assignment, tasks, cx);
                            }
                            Some(Err(error)) => {
                                logseq_todo::telemetry::error(
                                    "refresh-failed",
                                    "could not refresh tasks after jump",
                                    Some(&format!("{error:#}")),
                                );
                                app.error = Some(app.locale.error("error-refresh", error));
                            }
                            None => {}
                        }
                        if generation == app.graph_generation {
                            if assigned_id {
                                // Logseq waits for the file to settle before indexing its new ID.
                                let timer =
                                    cx.background_executor().timer(Duration::from_millis(2500));
                                cx.spawn(async move |this, cx| {
                                    timer.await;
                                    this.update(cx, |app, cx| {
                                        if generation == app.graph_generation {
                                            cx.open_url(&url);
                                        }
                                    })
                                    .ok();
                                })
                                .detach();
                            } else {
                                cx.open_url(&url);
                            }
                        }
                    }
                    Err(error) => {
                        if let Some(tasks) = refreshed {
                            app.apply_external(tasks, cx);
                        }
                        app.error = Some(app.locale.jump_error(&error));
                    }
                }
            },
            cx,
        );
    }

    fn apply_jump(
        &mut self,
        target: &Task,
        assignment: &SourceAssignment,
        tasks: Vec<Task>,
        cx: &mut Context<Self>,
    ) {
        let id = &assignment.id;
        if let Some(after) = tasks.iter().find(|task| task.id() == id) {
            let old_id = target.id();
            if let Err(error) = self.activity.record(target, after) {
                self.error = Some(self.locale.error("error-record-activity", error));
            }
            if self.selected.as_ref() == Some(old_id) {
                self.selected = Some(id.clone());
            }
            self.remap_row_picker(old_id, id);
            if let Some(expanded) = self.list_expansion.remove(old_id) {
                self.list_expansion.insert(id.clone(), expanded);
            }
            if let Some(editor) = self.editor.as_mut().filter(|editor| &editor.task == old_id) {
                editor.task = id.clone();
            }
            for draft in self
                .recovered_drafts
                .iter_mut()
                .filter(|draft| &draft.task == old_id)
            {
                draft.task = id.clone();
            }
            if let Some(undo) = self.undo.as_mut().filter(|undo| undo.task.id() == old_id) {
                undo.task = after.clone();
                assignment.rebase_undo(&mut undo.undo);
            }
            for command in &mut self.pending {
                match command {
                    Command::Edit { id: queued, .. } | Command::Jump(queued)
                        if queued == old_id =>
                    {
                        *queued = id.clone();
                    }
                    _ => {}
                }
            }
            if let Some(index) = self.task_index(old_id) {
                self.tasks[index] = after.clone();
            }
        }
        self.apply_external(tasks, cx);
    }

    /// Queues a reload after the file watcher reported external changes.
    pub(super) fn refresh(&mut self, changes: watch::FileChanges, cx: &mut Context<Self>) {
        self.log_refresh(&changes);
        self.enqueue(Command::Refresh(changes), cx);
    }

    pub(super) fn set_workflow(
        &mut self,
        workflow: super::workflow::Workflow,
        cx: &mut Context<Self>,
    ) {
        if self.root.is_some() && self.opening.is_none() {
            self.enqueue(Command::SetWorkflow(workflow), cx);
        }
    }

    fn apply_workflow(&mut self, result: anyhow::Result<logseq_graph::source::PreferredWorkflow>) {
        match result {
            Ok(workflow) => self.workflow = workflow.into(),
            Err(error) => self.error = Some(self.locale.error("error-read-workflow", error)),
        }
    }

    fn spawn_refresh(
        &mut self,
        mut store: TaskStore,
        changes: watch::FileChanges,
        cx: &mut Context<Self>,
    ) {
        let today = (self.clock)().date_naive();
        let operation = cx.background_executor().spawn(async move {
            let tasks = if changes.full {
                store.list(today, true).map(Some)
            } else {
                store.reload_paths(today, &changes.paths.into_iter().collect::<Vec<_>>())
            };
            let workflow = changes.full.then(|| store.preferred_workflow());
            (store, (tasks, workflow))
        });
        Self::finish_worker(
            operation,
            true,
            |app, (tasks, workflow), cx| {
                match tasks {
                    Ok(Some(tasks)) => {
                        logseq_todo::telemetry::note(
                            "refresh-applied",
                            &format!("tasks={}", tasks.len()),
                        );
                        app.apply_external(tasks, cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        logseq_todo::telemetry::error(
                            "refresh-failed",
                            "could not refresh tasks",
                            Some(&format!("{error:#}")),
                        );
                        app.error = Some(app.locale.error("error-refresh", error));
                    }
                }
                if let Some(workflow) = workflow {
                    app.apply_workflow(workflow);
                }
                if app.config.cards_enabled && app.leave.is_none() {
                    command::enqueue(&mut app.pending, Command::LoadCards);
                }
            },
            cx,
        );
    }

    /// Reads the cards for one command, and reports the result to the review that asked.
    ///
    /// A grade is followed by a read of the deck: a save feeds the next card's preview and the
    /// queue's reconciliation, and a refusal because the page moved on is recovered by matching
    /// the queue to the page as it is now. Both are issued under the review session, so a result
    /// arriving after the reader left that review changes nothing.
    fn spawn_cards(
        &mut self,
        mut store: TaskStore,
        review: Option<(Card, u8)>,
        scope: CardScope,
        cx: &mut Context<Self>,
    ) {
        let now = self.card_time();
        let operation = cx.background_executor().spawn(async move {
            let (result, deck) = match review {
                None => (None, Some(store.cards(&now))),
                Some((card, score)) => {
                    let result = store.review_card(&card, score, &now);
                    let deck = match &result {
                        Ok(()) => Some(store.cards(&now)),
                        Err(error) if stale_page(error).is_some() => Some(store.cards(&now)),
                        Err(_) => None,
                    };
                    (Some(result), deck)
                }
            };
            (store, (result, deck))
        });
        Self::finish_worker(
            operation,
            false,
            move |app, (reviewed, deck), cx| app.cards_loaded(scope, reviewed, deck, cx),
            cx,
        );
    }

    fn spawn_edit(
        &mut self,
        mut store: TaskStore,
        target: Task,
        change: Change,
        edit: u64,
        cx: &mut Context<Self>,
    ) {
        let today = (self.clock)().date_naive();
        let before = target.clone();
        let saving_title = match &change {
            Change::Title(title) => Some(title.clone()),
            _ => None,
        };
        // The write that resolves a draft is the retry from the Zoom seeded with it: an explicit
        // save of that task's title while the draft is held. The draft version is captured now
        // so a later conflict on the same task is not wiped by this write landing.
        let draft_edit = if saving_title.is_some()
            && self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.task == *before.id())
        {
            self.held_draft_of(before.id()).map(|draft| draft.edit)
        } else {
            None
        };
        let pending_undo = self.undo.as_ref().map(|undo| undo.undo.clone());
        let block_write = super::outliner::Queued::of(&change);
        let operation = cx.background_executor().spawn(async move {
            let (edited, error) = match store.edit(&target, change) {
                Ok(undo) => (Some((target, undo)), None),
                Err(error) => (None, Some(error)),
            };
            let tasks = store.list(today, error.is_some());
            let undo_current = pending_undo
                .as_ref()
                .is_none_or(|undo| store.status_undo_is_current(undo));
            (store, (tasks, edited, error, undo_current))
        });
        Self::finish_worker(
            operation,
            true,
            move |app, (tasks, edited, edit_error, undo_current), cx| {
                if !undo_current {
                    app.undo = None;
                }
                let written = matches!(
                    edit_error.as_ref().and_then(write_error),
                    Some(WriteError::ReReadAfterWrite { .. } | WriteError::IndexAfterWrite { .. })
                );
                if let Some(error) = &edit_error {
                    logseq_todo::telemetry::warning(
                        "edit-failed",
                        "task edit was refused or failed",
                        Some(edit_failure_kind(error)),
                    );
                }
                app.error = edit_error
                    .as_ref()
                    .map(|error| app.locale.edit_error(error));
                if saving_title.is_some()
                    && !written
                    && let Some(error) = &edit_error
                {
                    app.pending.retain(
                        |command| !matches!(command, Command::Jump(id) if id == before.id()),
                    );
                    if let Some(editor) = app
                        .editor
                        .as_ref()
                        .filter(|editor| &editor.task == before.id())
                    {
                        app.hold_conflicting_draft(
                            before.id(),
                            editor.input.read(cx).value().to_string(),
                            edit,
                        );
                        if matches!(error.downcast_ref(), Some(TaskEditError::Stale))
                            || matches!(
                                error.downcast_ref(),
                                Some(
                                    WriteError::StaleVersion { .. }
                                        | WriteError::Source(
                                            logseq_graph::source::SourceError::ChangedDuringWrite { .. }
                                        )
                                )
                            )
                        {
                            app.error = None;
                        }
                    }
                }
                if edit_error.is_some() || tasks.is_err() {
                    app.leave = None;
                }
                match tasks {
                    Ok(tasks) => {
                        // Only a write that stayed on disk can be reconciled as a completed edit.
                        let landed = edit_error.is_none() || written;
                        app.apply_edit(
                            tasks,
                            &before,
                            edited,
                            landed,
                            saving_title.is_some(),
                            block_write.as_ref(),
                            cx,
                        );
                        // A landed write resolves the draft only when it was the retry from the
                        // Zoom seeded with that exact draft version. Any other title write for
                        // the task (an inline edit that started from the task text, or a retry
                        // that met a newer conflict) leaves the held text alone. A failure above
                        // has already replaced the draft with what the editor held.
                        if landed
                            && let Some(token) = draft_edit
                            && let Some(index) = app
                                .recovered_drafts
                                .iter()
                                .position(|draft| draft.edit == token)
                        {
                            app.recovered_drafts.remove(index);
                            if app.draft_shown.as_ref() == Some(before.id()) {
                                app.draft_shown = None;
                            }
                        }
                        let title_queued = app.editor.as_ref().is_some_and(|editor| {
                            app.pending.iter().any(|command| {
                                matches!(
                                    command,
                                    Command::Edit { id, change: Change::Title(_) }
                                        if id == &editor.task
                                )
                            })
                        });
                        let outline_waiting = app.has_outline_draft();
                        if edit_error.is_none()
                            && app.leave.is_some()
                            && !title_queued
                            && !outline_waiting
                            && let Some(saved_title) = saving_title
                            && app
                                .editor
                                .as_ref()
                                .is_some_and(|editor| editor.input.read(cx).value() == saved_title)
                        {
                            app.editor = None;
                            app.zoom_full_page = false;
                            app.pane_resizing = false;
                            app.pane_resize_dirty = false;
                        }
                    }
                    Err(error) if edit_error.is_none() => {
                        logseq_todo::telemetry::error(
                            "refresh-failed",
                            "could not refresh tasks after edit",
                            Some(&format!("{error:#}")),
                        );
                        app.error = Some(app.locale.error("error-refresh", error));
                    }
                    Err(_) => {}
                }
                if let Some(write) = &block_write {
                    app.settle_block(before.id(), write, edit_error.is_some() && !written, cx);
                }
            },
            cx,
        );
    }

    /// Applies one completed edit: activity, animation, undo toast and editor bookkeeping.
    #[allow(clippy::too_many_arguments)]
    fn apply_edit(
        &mut self,
        tasks: Vec<Task>,
        target: &Task,
        edited: Option<(Task, Option<StatusUndo>)>,
        edit_ok: bool,
        title_edit: bool,
        block_write: Option<&super::outliner::Queued>,
        cx: &mut Context<Self>,
    ) {
        if edit_ok && !self.list_expansion.is_empty() {
            // Own writes preserve positions, even when folding a nested task changes its id.
            self.list_expansion = std::mem::take(&mut self.list_expansion)
                .into_iter()
                .filter_map(|(id, expanded)| {
                    let before = self.tasks.iter().find(|task| task.id() == &id)?;
                    let after = tasks.iter().find(|task| before.same_position(task))?;
                    Some((after.id().clone(), expanded))
                })
                .collect();
        }
        let after = tasks.iter().find(|task| target.same_position(task));
        let edited_id = after.map(|task| task.id().clone());
        if let Some(id) = edited_id.as_ref().filter(|id| *id != target.id()) {
            if edit_ok && self.selected.as_ref() == Some(target.id()) {
                self.selected = Some(id.clone());
            }
            if edit_ok {
                self.remap_row_picker(target.id(), id);
            }
            for command in &mut self.pending {
                if let Command::Jump(queued) = command
                    && queued == target.id()
                {
                    *queued = id.clone();
                }
            }
        }
        if let Some((before, undo)) = edited
            && let Some(after) = after
        {
            if let Err(error) = self.activity.record(&before, after) {
                self.error = Some(self.locale.error("error-record-activity", error));
            }
            if before.status != after.status {
                self.animate_status(before, after, undo, cx);
            } else if let Some(undo) = undo {
                self.show_undo(after, undo, cx);
            }
        }
        if edit_ok
            && let Some(sync) = &mut self.sync_title
            && sync.task == *target.id()
        {
            if !title_edit
                && let Some(after) = after
                && after.editable_text() == sync.persisted
            {
                sync.task = after.id().clone();
            } else {
                self.sync_title = None;
            }
        }
        self.close_stale_task_block(&tasks, edit_ok.then(|| target.id()), cx);
        self.tasks = tasks;
        self.reconcile_row_picker();
        // A title edit rewrites an idless task's text, so it gets a new id.
        if edit_ok && let Some(after) = edited_id.as_ref().filter(|id| *id != target.id()) {
            self.retarget_block_drafts(target.id(), after);
        }
        if let Some(editor) = &mut self.editor
            && *target.id() == editor.task
            && let Some(after) = edited_id
        {
            editor.task = after;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| self.task_index(&editor.task).is_none())
        {
            self.editor = None;
            self.zoom_full_page = false;
            self.pane_resizing = false;
        }
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.after_save.is_some())
        {
            if !edit_ok {
                if let Some(editor) = &mut self.editor {
                    editor.after_save = None;
                }
            } else if let Some(editor) = &self.editor
                && editor.block.is_none()
                && !self.drafts_waiting(block_write.map(|write| (target.id(), write)))
                && self.task_index(&editor.task).is_some_and(|index| {
                    editor.input.read(cx).value().trim() == self.tasks[index].editable_text()
                })
            {
                let next = self
                    .editor
                    .take()
                    .and_then(|mut editor| editor.after_save.take());
                if let Some(super::editor::AfterSave::Open(id)) = next {
                    self.open_after_save = Some(id);
                } else {
                    self.zoom_full_page = false;
                    self.pane_resizing = false;
                }
            }
        }
    }

    /// Keep the text of a title write that did not land, and close the editor that held it.
    ///
    /// The draft remembers the task, the graph and the write it belongs to, so the banner can
    /// reopen that task for comparison and retry while an unrelated write for the same task
    /// cannot be mistaken for the retry.
    fn hold_conflicting_draft(&mut self, id: &TaskId, text: String, edit: u64) {
        self.hold_recovered_draft(id, text, edit);
        self.editor = None;
        self.zoom_full_page = false;
        self.pane_resizing = false;
        self.open_after_save = None;
        self.leave = None;
        self.sync_title = None;
        self.pending.retain(|command| {
            !matches!(command, Command::Edit { id: target, change: Change::Title(_) } if target == id)
        });
    }

    /// Hold unsaved text whose write was refused, tagged with the task, graph and write it came
    /// from.
    ///
    /// There is one draft per task: a second conflict on the same task replaces the text, because
    /// the later text is the current version of the same unsaved work rather than more of it.
    /// Text for another task gets a draft of its own, so no rewrite can carry one task's text
    /// into another.
    pub(super) fn hold_recovered_draft(&mut self, task: &TaskId, text: String, edit: u64) {
        logseq_todo::telemetry::warning(
            "draft-held",
            "unsaved draft held after an external change",
            None,
        );
        // A draft held before any graph is known gets an empty path, which no open graph root
        // matches, so it can only be copied or dismissed.
        let graph = self.root.clone().unwrap_or_default();
        let draft = super::RecoveredDraft {
            graph,
            task: task.clone(),
            text,
            edit,
        };
        match self
            .recovered_drafts
            .iter()
            .position(|held| &held.task == task)
        {
            Some(index) => self.recovered_drafts[index] = draft,
            None => self.recovered_drafts.push(draft),
        }
        // A held draft blocks leaving, so a leave the refused write was waiting on is cancelled.
        self.leave = None;
    }

    /// The held draft the banner shows, and whose task the Zoom may be editing.
    ///
    /// Several drafts can be held at once; the notice works on one at a time. The reader picks
    /// one with the next-draft button; until then it follows the Zoom when the Zoom is on a held
    /// draft's task, and otherwise stays on the last draft it showed.
    pub(super) fn held_draft_index(&self) -> Option<usize> {
        let shown = self
            .draft_shown
            .as_ref()
            .and_then(|task| self.recovered_drafts.iter().position(|d| &d.task == task));
        let zoomed = self.editor.as_ref().and_then(|editor| {
            self.recovered_drafts
                .iter()
                .position(|draft| draft.task == editor.task)
        });
        shown.or(zoomed).or_else(|| {
            self.recovered_drafts
                .iter()
                .rposition(|draft| self.draft_task_index_of(draft).is_some())
                .or(self.recovered_drafts.len().checked_sub(1))
        })
    }

    /// The task one held draft belongs to, when the draft's graph is the graph open now and the
    /// task still resolves.
    fn draft_task_index_of(&self, draft: &super::RecoveredDraft) -> Option<usize> {
        if self.opening.is_some() || self.root.as_deref() != Some(draft.graph.as_path()) {
            return None;
        }
        self.task_index(&draft.task)
    }

    /// The banner's draft, when its graph is open and its task still resolves.
    pub(super) fn shown_draft_task_index(&self) -> Option<usize> {
        let index = self.held_draft_index()?;
        self.draft_task_index_of(&self.recovered_drafts[index])
    }

    /// Whether the banner should offer to reopen the shown draft's task: it resolves in the open
    /// graph and the Zoom is not already on it.
    pub(super) fn draft_can_reopen(&self) -> bool {
        self.shown_draft_task_index().is_some()
            && !self
                .editor
                .as_ref()
                .zip(self.held_draft_index())
                .is_some_and(|(editor, index)| editor.task == self.recovered_drafts[index].task)
    }

    /// The held draft for a task, if any: a Zoom on that task is the one seeded from it.
    ///
    /// A seeded Zoom is not an ordinary unsaved title: the text is already kept, so blurring or
    /// leaving it must not queue a write that rewrites the outside change the draft was held
    /// away from.
    pub(super) fn held_draft_of(&self, id: &TaskId) -> Option<&super::RecoveredDraft> {
        self.recovered_drafts.iter().find(|draft| &draft.task == id)
    }

    /// The text the copy action puts on the clipboard: the reopened editor's live text while it
    /// holds the shown draft, otherwise the held text itself.
    pub(super) fn draft_copy_text(&self, cx: &Context<Self>) -> Option<String> {
        let draft = self.recovered_drafts.get(self.held_draft_index()?)?;
        match &self.editor {
            Some(editor) if editor.task == draft.task => {
                Some(editor.input.read(cx).value().to_string())
            }
            _ => Some(draft.text.clone()),
        }
    }

    /// Drop the shown draft: the reader has decided its text is no longer needed.
    ///
    /// The notice describes the draft being dropped (a stale task or a refused title), so it goes
    /// with it. A reopened Zoom was seeded from the draft, so its title goes back to what the task
    /// reads now and the Zoom closes the way leaving it does: the dismissed text cannot be saved
    /// over the outside change by a later Escape or Back.
    pub(super) fn dismiss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.held_draft_index() else {
            return;
        };
        let draft = self.recovered_drafts.remove(index);
        self.draft_shown = None;
        if self.recovered_drafts.is_empty() {
            self.error = None;
        }
        self.sync_title = None;
        self.drop_queued_title(&draft.task, cx);
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.task == draft.task)
        {
            if let Some(index) = self.task_index(&draft.task) {
                let title = self.tasks[index].editable_text();
                if let Some(editor) = &self.editor {
                    editor
                        .input
                        .update(cx, |input, cx| input.set_value(title, window, cx));
                }
            }
            self.close_editor(window, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_external(&mut self, tasks: Vec<Task>, cx: &mut Context<Self>) {
        let offset = self.list.logical_scroll_top();
        // Entries are rebuilt from fresh indexes, so the anchor row travels as a task id.
        let anchor = offset
            .item_ix
            .checked_sub(1)
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| {
                let (index, section) = entry.anchor()?;
                Some((self.tasks.get(index)?.id().clone(), section))
            });
        self.close_stale_task_block(&tasks, None, cx);
        if let Some(editor) = &self.editor
            && let Some(previous) = self.tasks.iter().find(|task| task.id() == &editor.task)
        {
            let found = tasks.iter().find(|task| task.id() == &editor.task);
            let draft = editor.input.read(cx).value().to_string();
            let changed = found.is_none_or(|task| !previous.same_text(task));
            if changed && draft.trim() != previous.editable_text() {
                // An external rewrite must not swallow the user's unsaved text.
                let id = previous.id().clone();
                self.next_edit += 1;
                let edit = self.next_edit;
                self.hold_conflicting_draft(&id, draft, edit);
            } else if found.is_none() {
                self.editor = None;
                self.zoom_full_page = false;
                self.pane_resizing = false;
                self.sync_title = None;
            } else if let Some(task) = found {
                let persisted = task.editable_text();
                self.sync_title =
                    (persisted != previous.editable_text()).then(|| super::PendingTitleSync {
                        task: task.id().clone(),
                        field: draft,
                        persisted: persisted.to_string(),
                    });
            }
        }
        self.tasks = tasks;
        self.reconcile_row_picker();
        self.external_anchor = Some((offset, anchor));
    }

    /// Carry an open row picker to the task's new id when an edit or jump remaps it.
    fn remap_row_picker(&mut self, from: &TaskId, to: &TaskId) {
        if let Some((id, _)) = &mut self.row_picker
            && id == from
        {
            *id = to.clone();
        }
    }

    /// Drop a row picker whose task is gone, no longer has a row in the current view/filter, or
    /// is animating out of the list.
    fn reconcile_row_picker(&mut self) {
        let stale = self.row_picker.as_ref().is_some_and(|(id, _)| {
            self.task_index(id).is_none_or(|index| {
                let task = &self.tasks[index];
                !self.task_in_view(task) || self.row_leaving(task)
            })
        });
        if stale {
            self.row_picker = None;
        }
    }

    fn editor_has_pending_title_sync(&self, cx: &Context<Self>) -> bool {
        let Some(sync) = &self.sync_title else {
            return false;
        };
        let Some(editor) = &self.editor else {
            return false;
        };
        let Some(index) = self.task_index(&editor.task) else {
            return false;
        };
        editor.task == sync.task
            && editor.input.read(cx).value().as_ref() == sync.field
            && self.tasks[index].editable_text() == sync.persisted
    }
}

/// A short error class for diagnostics, never the error text: a write error can carry page names
/// and snapshots of user content.
fn edit_failure_kind(error: &anyhow::Error) -> &'static str {
    if let Some(error) = error.downcast_ref::<TaskEditError>() {
        return match error {
            TaskEditError::InvalidTitle => "invalid-title",
            TaskEditError::Stale => "stale",
            TaskEditError::Metadata => "metadata",
            TaskEditError::RepeatNeedsDate => "repeat-needs-date",
        };
    }
    if let Some(error) = write_error(error) {
        return match error {
            WriteError::StaleVersion { .. } => "stale-version",
            WriteError::Lock(_) => "lock",
            WriteError::Source(_) => "source",
            WriteError::Index(_) => "index",
            WriteError::Edit(_) => "edit-refused",
            WriteError::Engine(_) => "engine",
            WriteError::BlockNotFound { .. } => "block-not-found",
            WriteError::EphemeralNotFound { .. } => "ephemeral-not-found",
            WriteError::PageNotFound { .. } => "page-not-found",
            WriteError::RenameRefused { .. } => "rename-refused",
            WriteError::RenamePending { .. } => "rename-pending",
            WriteError::IndexAfterWrite { .. } => "index-after-write",
            WriteError::ReReadAfterWrite { .. } => "reread-after-write",
            _ => "write-error",
        };
    }
    "other"
}
