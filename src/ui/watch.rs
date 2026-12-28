use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use async_channel::Receiver;
use gpui::{Context, Task};
use logseq_graph::source::GraphSource;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::TodoApp;

/// Whether `path` is exactly the sequence of normal components in `expected`.
///
/// Comparing components rather than the rendered string makes `logseq/config.edn` match with
/// whichever separator the platform uses, and keeps a nested `pages/logseq/config.edn` or a
/// sibling `xlogseq/config.edn` from matching it.
fn is_exact(path: &Path, expected: &[&str]) -> bool {
    let mut components = path.components();
    expected.iter().all(|name| {
        matches!(
            components.next(),
            Some(Component::Normal(part)) if part.to_str() == Some(*name)
        )
    }) && components.next().is_none()
}

/// The graph-relative files whose change invalidates the whole listing.
fn is_graph_metadata(path: &Path) -> bool {
    is_exact(path, &["logseq", "config.edn"]) || is_exact(path, &["logseq", "srs-of-matrix.edn"])
}

/// The graph-relative directories whose own creation, removal or rename invalidates the listing.
fn is_graph_directory(path: &Path) -> bool {
    if is_exact(path, &[]) {
        return true;
    }
    for directory in ["pages", "journals", "logseq"] {
        if is_exact(path, &[directory]) {
            return true;
        }
    }
    false
}

#[derive(Default)]
pub(super) struct FileChanges {
    pub full: bool,
    pub paths: BTreeSet<PathBuf>,
    /// Why this refresh was scheduled, for diagnostics; never user content.
    pub reasons: BTreeSet<String>,
    /// Watcher errors folded into this batch.
    pub errors: Vec<String>,
}

impl FileChanges {
    /// Changes that cover the whole graph, e.g. a manual refresh.
    #[cfg(test)]
    pub(super) fn everything() -> Self {
        Self::full("manual-refresh")
    }

    /// A whole-graph refresh with a diagnostic reason.
    pub(super) fn full(reason: &'static str) -> Self {
        Self {
            full: true,
            reasons: [reason.to_owned()].into(),
            ..Self::default()
        }
    }

    /// Folds another batch in; `full` is sticky and the paths union.
    pub(super) fn merge(&mut self, other: Self) {
        self.full |= other.full;
        self.paths.extend(other.paths);
        self.reasons.extend(other.reasons);
        self.errors.extend(other.errors);
    }

    fn add(&mut self, root: &Path, event: notify::Result<Event>) -> bool {
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.full = true;
                self.reasons.insert("watcher-error".to_owned());
                self.errors.push(error.to_string());
                return true;
            }
        };
        let mut relevant = event.need_rescan();
        if relevant {
            self.reasons.insert("rescan-required".to_owned());
        }
        self.full |= relevant;
        if matches!(event.kind, EventKind::Access(_)) {
            return relevant;
        }
        for path in event.paths {
            let Ok(path) = path.strip_prefix(root) else {
                continue;
            };
            if is_graph_metadata(path) {
                relevant = true;
                self.full = true;
                self.reasons.insert("graph-metadata-changed".to_owned());
            } else if is_graph_directory(path)
                && matches!(
                    event.kind,
                    EventKind::Create(_)
                        | EventKind::Remove(_)
                        | EventKind::Modify(notify::event::ModifyKind::Name(_))
                )
            {
                relevant = true;
                self.full = true;
                self.reasons.insert("graph-directory-changed".to_owned());
            } else if GraphSource::is_page_path(path) {
                relevant = true;
                self.paths.insert(path.to_owned());
                self.reasons.insert("page-changed".to_owned());
            }
        }
        relevant
    }
}

pub(super) type Events = Receiver<notify::Result<Event>>;

/// Keeps a platform file watch alive; dropping it stops events for the graph.
pub(super) struct Watch {
    /// `None` only for the test stub; a real watch always carries its platform watcher.
    _native: Option<RecommendedWatcher>,
}

impl Watch {
    /// A guard with no platform watch behind it, for tests that exercise the session's state.
    #[cfg(test)]
    pub(super) fn stub() -> Self {
        Self { _native: None }
    }
}

/// How the app starts a watcher. A field on [`TodoApp`] so tests can supply their own start
/// without starting a platform watch.
pub(super) type Starter = fn(&Path) -> notify::Result<(Watch, Events)>;

pub(super) fn watch(root: &Path) -> notify::Result<(Watch, Events)> {
    let (send, events) = async_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = send.try_send(event);
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok((
        Watch {
            _native: Some(watcher),
        },
        events,
    ))
}

/// How long to wait for a single save's burst of events to stop before refreshing.
const SETTLE: Duration = Duration::from_millis(60);
const MAX_WAIT: Duration = Duration::from_millis(250);

pub(super) fn listen(root: PathBuf, events: Events, cx: &mut Context<TodoApp>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let executor = cx.background_executor().clone();
        while let Ok(event) = events.recv().await {
            let mut changes = FileChanges::default();
            if !changes.add(&root, event) {
                continue;
            }
            let deadline = executor.now() + MAX_WAIT;
            loop {
                let remaining = deadline.saturating_duration_since(executor.now());
                executor.timer(SETTLE.min(remaining)).await;
                let mut quiet = true;
                while let Ok(event) = events.try_recv() {
                    quiet &= !changes.add(&root, event);
                    if executor.now() >= deadline {
                        break;
                    }
                }
                if quiet || executor.now() >= deadline {
                    break;
                }
            }
            if this.update(cx, |app, cx| app.refresh(changes, cx)).is_err() {
                return;
            }
        }
        logseq_todo::telemetry::note("watcher-stream-ended", "file watcher event stream closed");
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind, RenameMode};

    #[test]
    fn batches_both_sides_of_a_rename_without_tracking_access_or_non_pages() {
        let root = PathBuf::from("graph");
        let mut changes = FileChanges::default();
        changes.add(
            &root,
            Ok(Event::new(EventKind::Access(AccessKind::Any)).add_path(root.join("pages/Read.md"))),
        );
        let from = root.join("pages/Old.md");
        let to = root.join("journals/New.MD");
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(from)
            .add_path(to)
            .add_path(root.join("pages/.swap.md"))
            .add_path(root.join("assets/Notes.md"));
        changes.add(&root, Ok(rename.clone()));
        changes.add(&root, Ok(rename));
        assert_eq!(
            changes.paths,
            ["journals/New.MD", "pages/Old.md"]
                .map(PathBuf::from)
                .into()
        );
        assert!(!changes.full);
    }

    #[test]
    fn graph_metadata_matches_by_path_component() {
        let root = PathBuf::from("graph");
        for relative in [
            PathBuf::from("logseq").join("config.edn"),
            PathBuf::from("logseq").join("srs-of-matrix.edn"),
        ] {
            let mut changes = FileChanges::default();
            let event =
                Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(&relative));
            assert!(changes.add(&root, Ok(event)), "{relative:?} must refresh");
            assert!(changes.full, "{relative:?} must refresh everything");
        }
        for relative in [
            PathBuf::from("xlogseq").join("config.edn"),
            PathBuf::from("pages").join("logseq").join("config.edn"),
            PathBuf::from("logseq").join("config.edn.bak"),
            PathBuf::from("logseq").join("config").join("edn"),
            PathBuf::from("other").join("logseq").join("config.edn"),
        ] {
            let mut changes = FileChanges::default();
            let event =
                Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(&relative));
            assert!(
                !changes.add(&root, Ok(event)),
                "{relative:?} is not graph metadata"
            );
            assert!(!changes.full, "{relative:?} must not refresh everything");
            assert!(
                changes.paths.is_empty(),
                "{relative:?} must not be treated as a page"
            );
        }
    }

    #[test]
    fn graph_metadata_matches_native_and_windows_separators() {
        let root = PathBuf::from("graph");
        // Built from parts, so this is `logseq\config.edn` on Windows and `logseq/config.edn` on
        // Unix: the same component match has to hold on both platforms.
        let relative: PathBuf = ["logseq", "config.edn"].iter().collect();
        let mut changes = FileChanges::default();
        assert!(changes.add(
            &root,
            Ok(Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(&relative)))
        ));
        assert!(changes.full);

        #[cfg(windows)]
        {
            let mut changes = FileChanges::default();
            assert!(
                changes.add(
                    &root,
                    Ok(Event::new(EventKind::Modify(ModifyKind::Any))
                        .add_path(root.join(r"logseq\config.edn")))
                )
            );
            assert!(changes.full);
        }
    }

    #[test]
    fn creating_a_graph_directory_triggers_a_full_refresh() {
        let root = PathBuf::from("graph");
        for directory in ["pages", "journals", "logseq"] {
            let mut changes = FileChanges::default();
            let event =
                Event::new(EventKind::Create(CreateKind::Folder)).add_path(root.join(directory));
            assert!(
                changes.add(&root, Ok(event)),
                "creating {directory}/ must refresh the graph"
            );
            assert!(
                changes.full,
                "creating {directory}/ must refresh everything"
            );
        }
        // A file created inside pages is a path reload, not a full rescan.
        let mut changes = FileChanges::default();
        let page = PathBuf::from("pages").join("New.md");
        let event = Event::new(EventKind::Create(CreateKind::File)).add_path(root.join(&page));
        assert!(changes.add(&root, Ok(event)));
        assert!(!changes.full);
        assert_eq!(changes.paths, [page].into());
    }
}
