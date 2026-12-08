use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::Duration,
};

use async_channel::Receiver;
use gpui::{Context, Task};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::TodoApp;

#[derive(Default)]
pub(super) struct FileChanges {
    pub full: bool,
    pub paths: BTreeSet<PathBuf>,
}

impl FileChanges {
    /// Changes that cover the whole graph, e.g. a manual refresh.
    pub(super) fn everything() -> Self {
        Self {
            full: true,
            ..Self::default()
        }
    }

    /// Folds another batch in; `full` is sticky and the paths union.
    pub(super) fn merge(&mut self, other: Self) {
        self.full |= other.full;
        self.paths.extend(other.paths);
    }

    fn add(&mut self, root: &Path, event: notify::Result<Event>) -> bool {
        let Ok(event) = event else {
            self.full = true;
            return true;
        };
        let mut relevant = event.need_rescan();
        self.full |= relevant;
        if matches!(event.kind, EventKind::Access(_)) {
            return relevant;
        }
        for path in event.paths {
            let Ok(path) = path.strip_prefix(root) else {
                continue;
            };
            if matches!(
                path.to_str(),
                Some("logseq/config.edn" | "logseq/srs-of-matrix.edn")
            ) || (matches!(path.to_str(), Some("" | "pages" | "journals" | "logseq"))
                && matches!(
                    event.kind,
                    EventKind::Create(_)
                        | EventKind::Remove(_)
                        | EventKind::Modify(notify::event::ModifyKind::Name(_))
                ))
            {
                relevant = true;
                self.full = true;
            } else if path.components().count() == 2
                && (path.starts_with("pages") || path.starts_with("journals"))
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                && path
                    .file_name()
                    .is_some_and(|name| !name.as_encoded_bytes().starts_with(b"."))
            {
                relevant = true;
                self.paths.insert(path.to_owned());
            }
        }
        relevant
    }
}

pub(super) type Events = Receiver<notify::Result<Event>>;

pub(super) fn watch(root: &Path) -> notify::Result<(RecommendedWatcher, Events)> {
    let (send, events) = async_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = send.try_send(event);
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok((watcher, events))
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, ModifyKind, RenameMode};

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
}
