//! The app's single work queue: every store operation goes through it.

use std::{collections::VecDeque, path::PathBuf};

use async_channel::Sender;
use logseq_todo::mcp::Request;
use logseq_todo::tasks::{Card, Change, TaskId};

use super::cards::CardScope;
use super::watch::FileChanges;
use super::workflow::Workflow;

/// One unit of work for the graph worker.
///
/// The worker runs one command at a time against the store, so issuing a command while other work
/// is in flight queues it instead of dropping it.
pub(super) enum Command {
    /// Open a new graph and replace the current store.
    Open(PathBuf),
    /// Write one change to one task, resolved by id when the command runs.
    Edit {
        id: TaskId,
        change: Change,
    },
    /// Resolve a task's source link, assigning a durable id if necessary.
    Jump(TaskId),
    /// Reload the graph after external file changes.
    Refresh(FileChanges),
    SetWorkflow(Workflow),
    LoadCards,
    ReviewCard {
        card: Card,
        score: u8,
        /// The review session that pressed the grade. A result that comes home after the reader
        /// has left that review belongs to a queue that no longer exists.
        scope: CardScope,
    },
    /// One MCP request, answered on `reply` when the command runs.
    Mcp {
        request: Request,
        reply: Sender<String>,
    },
}

/// Places `command` at the end of the work queue, returning whether it is now queued.
///
/// Merging is limited to work that is provably equivalent:
/// - a `Refresh` only reads the graph, so it folds into the pending refresh with `full` sticky and
///   the paths unioned;
/// - an `Edit` is a write against a task id resolved when it runs, so edits keep FIFO order and are
///   never coalesced;
/// - an `Open` switches graphs, so pending work for the previous graph is discarded, as is any
///   command that arrives while an open is still queued.
pub(super) fn enqueue(pending: &mut VecDeque<Command>, command: Command) -> bool {
    if !matches!(command, Command::Open(_)) && matches!(pending.back(), Some(Command::Open(_))) {
        return false;
    }
    match command {
        Command::Open(path) => {
            for dropped in pending.drain(..) {
                if let Command::Mcp { request, reply } = dropped {
                    let _ = reply.try_send(logseq_todo::mcp::graph_changed(&request.id));
                }
            }
            pending.push_back(Command::Open(path));
        }
        Command::Refresh(changes) => {
            let queued = pending.iter_mut().rev().find_map(|command| match command {
                Command::Refresh(queued) => Some(queued),
                _ => None,
            });
            match queued {
                Some(queued) => queued.merge(changes),
                None => pending.push_back(Command::Refresh(changes)),
            }
        }
        Command::LoadCards => {
            if !matches!(pending.back(), Some(Command::LoadCards)) {
                pending.push_back(command);
            }
        }
        Command::Edit { .. }
        | Command::SetWorkflow(_)
        | Command::Jump(_)
        | Command::Mcp { .. }
        | Command::ReviewCard { .. } => pending.push_back(command),
    }
    true
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use chrono::NaiveDate;
    use logseq_graph::domain::TaskMarker;
    use logseq_todo::mcp::{Request, RequestKind};
    use logseq_todo::tasks::{Change, TaskId, TaskStore};
    use serde_json::json;

    use super::*;

    /// Mints the ids of a page of `count` tasks; `TaskId` has no public constructor.
    fn ids(count: usize) -> Vec<TaskId> {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        std::fs::create_dir_all(&pages).unwrap();
        let source = (0..count)
            .map(|index| {
                format!("- TODO task {index}\n  id:: 61111111-1111-1111-1111-{index:012}\n")
            })
            .collect::<String>();
        std::fs::write(pages.join("Tasks.md"), source).unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        store
            .list(today, false)
            .unwrap()
            .into_iter()
            .map(|task| task.id().clone())
            .collect()
    }

    fn changes(full: bool, paths: &[&str]) -> FileChanges {
        FileChanges {
            full,
            paths: paths.iter().map(PathBuf::from).collect(),
            ..Default::default()
        }
    }

    fn refresh(pending: &VecDeque<Command>, index: usize) -> &FileChanges {
        let Some(Command::Refresh(changes)) = pending.get(index) else {
            panic!("expected a queued refresh at {index}");
        };
        changes
    }

    fn edit_ids(pending: &VecDeque<Command>) -> Vec<TaskId> {
        pending
            .iter()
            .filter_map(|command| match command {
                Command::Edit { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_refresh_folds_into_the_pending_one_and_keeps_full_and_paths() {
        let mut pending = VecDeque::new();
        enqueue(
            &mut pending,
            Command::Refresh(changes(false, &["pages/A.md"])),
        );
        enqueue(
            &mut pending,
            Command::Refresh(changes(true, &["journals/B.md"])),
        );
        enqueue(
            &mut pending,
            Command::Refresh(changes(false, &["pages/C.md", "pages/A.md"])),
        );
        assert_eq!(pending.len(), 1);
        let queued = refresh(&pending, 0);
        assert!(queued.full, "full must stay sticky");
        assert_eq!(
            queued.paths,
            ["journals/B.md", "pages/A.md", "pages/C.md"]
                .map(PathBuf::from)
                .into()
        );
    }

    #[test]
    fn edits_keep_fifo_order_and_are_never_coalesced() {
        let ids = ids(2);
        let mut pending = VecDeque::new();
        enqueue(
            &mut pending,
            Command::Edit {
                id: ids[0].clone(),
                change: Change::Complete,
            },
        );
        enqueue(
            &mut pending,
            Command::Edit {
                id: ids[0].clone(),
                change: Change::Title("renamed".to_owned()),
            },
        );
        enqueue(
            &mut pending,
            Command::Edit {
                id: ids[1].clone(),
                change: Change::Status(TaskMarker::Todo),
            },
        );
        assert_eq!(
            edit_ids(&pending),
            [ids[0].clone(), ids[0].clone(), ids[1].clone()]
        );
    }

    #[test]
    fn a_refresh_never_hides_an_edit_queued_around_it() {
        let ids = ids(1);
        let mut pending = VecDeque::new();
        enqueue(
            &mut pending,
            Command::Refresh(changes(false, &["pages/A.md"])),
        );
        enqueue(
            &mut pending,
            Command::Edit {
                id: ids[0].clone(),
                change: Change::Complete,
            },
        );
        enqueue(
            &mut pending,
            Command::Refresh(changes(false, &["pages/B.md"])),
        );
        assert_eq!(pending.len(), 2);
        let queued = refresh(&pending, 0);
        assert_eq!(
            queued.paths,
            ["pages/A.md", "pages/B.md"].map(PathBuf::from).into()
        );
        assert_eq!(edit_ids(&pending), [ids[0].clone()]);
    }

    #[test]
    fn mcp_requests_keep_fifo_order_and_open_replies_instead_of_dropping_them() {
        let mut pending = VecDeque::new();
        let (reply, answers) = async_channel::bounded(1);
        enqueue(
            &mut pending,
            Command::Mcp {
                request: Request {
                    id: json!(7),
                    kind: RequestKind::Discover,
                },
                reply,
            },
        );
        enqueue(
            &mut pending,
            Command::Refresh(changes(false, &["pages/A.md"])),
        );
        assert_eq!(pending.len(), 2);
        assert!(matches!(pending.front(), Some(Command::Mcp { .. })));

        enqueue(&mut pending, Command::Open(PathBuf::from("next")));
        let response = answers.recv_blocking().unwrap();
        assert!(response.contains("graph changed"), "{response}");
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn opening_a_graph_discards_pending_work_for_the_previous_one() {
        let ids = ids(1);
        let mut pending = VecDeque::new();
        enqueue(
            &mut pending,
            Command::Edit {
                id: ids[0].clone(),
                change: Change::Complete,
            },
        );
        enqueue(&mut pending, Command::Refresh(changes(true, &[])));
        enqueue(&mut pending, Command::Open(PathBuf::from("first")));
        enqueue(&mut pending, Command::Open(PathBuf::from("second")));
        assert_eq!(pending.len(), 1);
        let Some(Command::Open(path)) = pending.front() else {
            panic!("expected the last open");
        };
        assert_eq!(path, Path::new("second"));
        // Work that arrives while an open is queued belongs to the previous graph.
        assert!(!enqueue(&mut pending, Command::Refresh(changes(true, &[]))));
        assert!(!enqueue(
            &mut pending,
            Command::Edit {
                id: ids[0].clone(),
                change: Change::Complete,
            },
        ));
        assert_eq!(pending.len(), 1);
    }
}
