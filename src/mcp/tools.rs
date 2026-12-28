//! Tool execution over the app's loaded task model and its single-writer store.

use std::path::Path;

use chrono::NaiveDate;
use logseq_graph::{
    document::EditError,
    domain::{PlanningKind, TaskMarker, page_name_key},
    engine::{WriteError, WriteState},
    source::{LockError, SourceError},
};
use serde_json::{Value, json};

use crate::{
    presentation::task_hierarchy,
    sidecar::{DEFAULT_TTL_SECS, Sidecar, SidecarError, now_secs},
    tasks::{
        Change, Horizon, NewTaskParent, PartialCreate, StaleReference, Task, TaskEditError,
        TaskStore, View, status_group,
    },
};

fn ok(data: Value) -> Value {
    let text = serde_json::to_string(&data).unwrap_or_default();
    json!({
        "resultType": "complete",
        "content": [{ "type": "text", "text": text }],
        "structuredContent": data,
        "isError": false,
    })
}

/// `op_id` once made a retried write answer with the first block. A caller still sending it
/// expects that, so it is refused rather than ignored into a duplicate.
fn retired_op_id(args: &Value) -> Option<Value> {
    args.get("op_id").map(|_| {
        tool_error(
            "invalid_arguments",
            "op_id is no longer supported and a repeated call writes again; read the page before retrying.",
        )
    })
}

pub(super) fn tool_error(code: &str, message: impl std::fmt::Display) -> Value {
    tool_error_with(code, message, json!({}))
}

/// A tool failure, plus the facts a caller needs to decide what to do about it.
///
/// The details sit next to `code` and `message` under `error`, so every failure has one shape: the
/// caller switches on `error.code` and reads only the fields that code promises.
fn tool_error_with(code: &str, message: impl std::fmt::Display, details: Value) -> Value {
    let mut error = json!({ "code": code, "message": message.to_string() });
    if let (Some(error), Value::Object(details)) = (error.as_object_mut(), details) {
        error.extend(details);
    }
    let data = json!({ "error": error });
    let text = serde_json::to_string(&data).unwrap_or_default();
    json!({
        "resultType": "complete",
        "content": [{ "type": "text", "text": text }],
        "structuredContent": data,
        "isError": true,
    })
}

/// The code a failed graph operation reports, chosen by what the caller can do about it.
///
/// `stale` means an address no longer names what it was read from — the page moved on under it, or
/// the block its id named is gone — so the caller lists again and retries against what the graph
/// holds now. `busy` means another writer held the graph lock for the whole wait budget and nothing
/// was read or written, so repeating the same call is safe. `write` is everything else, including
/// refusals no retry can fix, and it means stop and report rather than loop.
///
/// The classification lives here, in one function, because a code spread over the call sites drifts:
/// a caller deciding whether to re-read has to be able to trust the code it got.
fn failure_code(error: &anyhow::Error) -> &'static str {
    // A reference that expired before reaching the graph (for example a `create_task` parent that
    // was rewritten or renamed) is the caller's cue to list again, exactly like a refused
    // ephemeral write.
    if error
        .chain()
        .any(|cause| cause.downcast_ref::<StaleReference>().is_some())
    {
        return "stale";
    }
    // The refusal can sit anywhere in the chain: a store layer that adds context keeps the cause,
    // and the caller acts on the reason rather than on which layer wrapped it. Looking only at the
    // top of the chain would report a wrapped `StaleVersion` as `write` and cost the caller the
    // re-read it needed.
    let Some(error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<WriteError>())
    else {
        return "write";
    };
    match error {
        WriteError::StaleVersion { .. }
        | WriteError::OverwrittenAfterWrite { .. }
        | WriteError::Source(SourceError::ChangedDuringWrite { .. })
        | WriteError::BlockNotFound { .. }
        | WriteError::EphemeralNotFound { .. }
        | WriteError::Edit(EditError::BlockNotFound | EditError::PathOutOfRange) => "stale",
        // The lock file itself could not be opened, which retrying cannot fix; only losing the
        // race for it is `busy`.
        WriteError::Lock(LockError::Busy { .. }) => "busy",
        _ => "write",
    }
}

/// The library's own answer to whether a failed write may already have changed the file.
///
/// A write can fail after the source bytes were replaced, so the answer carries
/// [`WriteState`] instead of letting the caller infer "nothing was written" from an error code.
fn write_state(error: &anyhow::Error) -> Value {
    let Some(error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<WriteError>())
    else {
        return json!({});
    };
    json!({
        "write_state": match error.write_state() {
            WriteState::FileChanged => "file_changed",
            WriteState::Unwritten => "unwritten",
        },
    })
}

/// Turn a failed store write into the tool result that reports it.
fn write_failure(error: anyhow::Error) -> Value {
    let code = failure_code(&error);
    let details = write_state(&error);
    tool_error_with(code, error, details)
}

fn strings(args: &Value, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{key} must be an array of strings"))
            })
            .collect(),
        Some(_) => Err(format!("{key} must be an array of strings")),
    }
}

/// The code a write addressed by a task reference answers with.
///
/// A reference that names no task is the caller's to act on — list again — so it is decided before
/// [`failure_code`], which only knows what the graph itself refused.
fn bullet_error_code(error: &anyhow::Error) -> &'static str {
    match error
        .chain()
        .find_map(|cause| cause.downcast_ref::<StaleReference>())
    {
        Some(StaleReference) => "stale",
        None => match error.downcast_ref::<TaskEditError>() {
            Some(TaskEditError::Stale) => "stale",
            Some(TaskEditError::InvalidTitle) => "invalid_arguments",
            Some(TaskEditError::Metadata) => "wrong_target",
            // A repeater is written through the app's own control, never through a tool that
            // addresses a task by reference; a caller asking for one is asking for a write this
            // surface does not have.
            Some(TaskEditError::RepeatNeedsDate) => "wrong_target",
            None => failure_code(error),
        },
    }
}

/// Turn a failed write that addresses a task reference into the result that reports it.
fn bullet_failure(error: anyhow::Error) -> Value {
    let code = bullet_error_code(&error);
    let details = write_state(&error);
    tool_error_with(code, error, details)
}

/// The tool result for a sidecar refusal.
///
/// Every variant gets its own code, because each one asks the caller for something different: wait
/// for another holder, stop writing and re-claim, or leave the block to a human. `store` covers
/// both ways the machine-local state can fail to answer (it cannot be opened, or SQLite refused).
fn sidecar_failure(error: SidecarError) -> Value {
    match error {
        SidecarError::StoreUnavailable => tool_error(
            "store",
            "The machine-local leases are unavailable: there is no configuration directory for them",
        ),
        SidecarError::Sql(message) => tool_error(
            "store",
            format!("The machine-local leases could not be read or written: {message}"),
        ),
        SidecarError::LeaseHeld { expires_at } => tool_error_with(
            "lease_held",
            format!("The task is leased until {expires_at} (Unix seconds)"),
            json!({ "expires_at": expires_at }),
        ),
        SidecarError::FencingRejected { current } => tool_error_with(
            "fencing_rejected",
            format!("The fencing token is not current; the current token is {current}"),
            json!({ "current": current }),
        ),
        SidecarError::AnchorMissing => tool_error(
            "anchor_missing",
            "The block the lease was bound to was rewritten, moved or merged; nothing was written and a human has to re-bind it",
        ),
        SidecarError::NotFound => tool_error("not_found", "No such lease on this machine"),
    }
}

/// The sidecar that holds this graph's leases.
///
/// Tests redirect it to a temporary file: a test run must never create the user's real state file,
/// and each test owns its own lease table.
fn open_sidecar(root: &Path) -> Result<Sidecar, SidecarError> {
    #[cfg(test)]
    {
        let _ = root;
        Sidecar::open_at(test_sidecar::path())
    }
    #[cfg(not(test))]
    {
        Sidecar::open(root)
    }
}

/// Open a graph's sidecar for a tool, answering `store` when it cannot be reached.
fn graph_sidecar(store: &TaskStore) -> Result<Sidecar, Value> {
    open_sidecar(store.root()).map_err(sidecar_failure)
}

/// The anchor presented when the task a lease was bound to no longer resolves.
///
/// No task reference has this spelling, so [`Sidecar::check`] validates the fencing token first and
/// then answers [`SidecarError::AnchorMissing`] for it, instead of this layer guessing which block
/// took the old one's place.
const MISSING_ANCHOR: &str = "anchor:missing";

/// The anchor a leased write presents: the task's reference as the graph holds it now.
fn fresh_anchor(store: &mut TaskStore, task_id: &str, today: NaiveDate) -> Result<String, Value> {
    let resolved = store.resolve_id(task_id);
    let listed = store.list(today, true).map_err(|error| {
        tool_error(
            failure_code(&error),
            format!("The graph could not be read: {error}"),
        )
    })?;
    Ok(listed
        .into_iter()
        .find(|task| task.reference_id() == resolved)
        .map_or_else(|| MISSING_ANCHOR.to_owned(), |task| task.reference_id()))
}

/// Refuse a Markdown write that a live lease does not authorise, before the graph is touched.
///
/// Ownership is consulted only when a lease is live: a graph nobody claimed keeps the behaviour it
/// had before leases existed, and a `fencing_token` sent there is ignored. `anchor` is called only
/// for a leased task, because resolving the identity costs a fresh read.
fn guard_write(
    store: &mut TaskStore,
    task_id: &str,
    args: &Value,
    anchor: impl FnOnce(&mut TaskStore) -> Result<String, Value>,
) -> Result<(), Value> {
    let sidecar = graph_sidecar(store)?;
    let now = now_secs();
    let Some(lease) = sidecar.lease_for(task_id, now).map_err(sidecar_failure)? else {
        return Ok(());
    };
    let Some(token) = fencing_token(args)? else {
        return Err(sidecar_failure(SidecarError::LeaseHeld {
            expires_at: lease.expires_at,
        }));
    };
    let anchor = anchor(store)?;
    sidecar
        .check(task_id, token, &anchor, now)
        .map_err(sidecar_failure)
}

/// Follow a reference change caused by our own status write, so the lease keeps fencing the task.
fn rekey_after_write(store: &TaskStore, old: &str, new: &str) -> Result<(), Value> {
    if old == new {
        return Ok(());
    }
    let mut sidecar = graph_sidecar(store)?;
    sidecar
        .rekey(old, new, now_secs())
        .map(|_| ())
        .map_err(sidecar_failure)
}

/// The optional fencing token a write carries while its task is leased.
fn fencing_token(args: &Value) -> Result<Option<u64>, Value> {
    optional_u64(args, "fencing_token").map_err(|error| tool_error("invalid_arguments", error))
}

fn optional_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a non-negative integer")),
    }
}

fn required_u64(args: &Value, key: &str) -> Result<u64, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{key} is required and must be a non-negative integer"))
}

fn required_u32(args: &Value, key: &str) -> Result<u32, String> {
    let value = args.get(key).ok_or_else(|| format!("{key} is required"))?;
    let number = value
        .as_u64()
        .ok_or_else(|| format!("{key} must be a non-negative integer"))?;
    u32::try_from(number).map_err(|_| format!("{key} must fit in an unsigned 32-bit integer"))
}

fn optional_string(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let value = value.trim();
            Ok((!value.is_empty()).then(|| value.to_owned()))
        }
        Some(_) => Err(format!("{key} must be a string")),
    }
}

#[cfg(test)]
mod test_sidecar {
    use std::cell::RefCell;
    use std::path::PathBuf;

    thread_local! {
        static SCRATCH: RefCell<Option<tempfile::TempDir>> = const { RefCell::new(None) };
        static PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// This test's state file: one temporary directory per test thread, created on first use.
    ///
    /// Tests run in parallel and each has its own thread, so one test's lease cannot hide another
    /// test's claim, and the user's real configuration directory is never opened.
    pub(super) fn path() -> PathBuf {
        if let Some(path) = PATH.with(|slot| slot.borrow().clone()) {
            return path;
        }
        SCRATCH.with(|scratch| {
            let mut scratch = scratch.borrow_mut();
            let directory = scratch
                .get_or_insert_with(|| tempfile::tempdir().expect("a temporary sidecar directory"));
            let path = directory.path().join("state.sqlite");
            PATH.with(|slot| *slot.borrow_mut() = Some(path.clone()));
            path
        })
    }
}

fn required_string(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} is required"))
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Fold separators so a repo name can find a page named with spaces.
fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if matches!(c, '-' | '_' | '/' | '.') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn matches(haystack: &str, keywords: &[String]) -> bool {
    let haystack = normalize(haystack);
    keywords
        .iter()
        .all(|word| haystack.contains(&normalize(word)))
}

fn task_fields(task: &Task, today: NaiveDate, horizon: Horizon) -> Value {
    let views: Vec<_> = [View::Today, View::Overdue]
        .into_iter()
        .filter(|view| view.includes(task, today, horizon))
        .map(|view| view.label())
        .collect();
    json!({
        "id": task.reference_id(),
        "title": task.title_text(),
        "status": task.status.as_str(),
        "priority": task.priority().map(|priority| priority.as_str()),
        "page": task.page(),
        "journal_date": task.journal_date().map(|day| day.to_string()),
        "scheduled": task.date(PlanningKind::Scheduled).map(|day| day.to_string()),
        "deadline": task.date(PlanningKind::Deadline).map(|day| day.to_string()),
        "views": views,
        "child_count": task.outline().len(),
    })
}

fn current(tasks: &[Task], today: NaiveDate, horizon: Horizon, keywords: &[String]) -> Vec<usize> {
    (0..tasks.len())
        .filter(|&index| {
            let task = &tasks[index];
            View::Today.includes(task, today, horizon)
                && (keywords.is_empty()
                    || matches(&format!("{} {}", task.title_text(), task.page()), keywords))
        })
        .collect()
}

fn active(task: &Task, include_done: bool) -> bool {
    include_done
        || !matches!(
            status_group(task.status),
            TaskMarker::Done | TaskMarker::Canceled
        )
}

fn haystack(task: &Task) -> String {
    let mut parts = vec![task.title_text().to_owned(), task.page().to_owned()];
    parts.extend(task.tags().iter().map(|tag| tag.name.clone()));
    parts.extend(
        task.outline()
            .iter()
            .map(|entry| entry.bullet().text().to_owned()),
    );
    parts.join("\n")
}

fn snippet(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= 120 {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(117).collect();
    out.push('…');
    out
}

fn page_match(task: &Task, input: &str) -> bool {
    if let Ok(day) = NaiveDate::parse_from_str(input, "%Y-%m-%d") {
        return task.journal_date() == Some(day);
    }
    let page = task.page();
    normalize(page) == normalize(input) || page_name_key(page) == page_name_key(input)
}

/// The task as the graph holds it now.
///
/// `id` is resolved through the remaps this process recorded for its own writes, and then has to
/// appear in a freshly listed set. Nothing is inferred from a position: a task deleted by an
/// external edit would otherwise hand its slot to whatever moved into it.
///
/// `Err` is the finished tool result, because a caller that cannot address the task has nothing to
/// do but return it — and a read that failed cannot say whether the id still names a task, so the
/// answer names the failure itself: a lock another writer held is `busy`, not a missing task.
fn fresh_task(store: &mut TaskStore, id: &str, today: NaiveDate) -> Result<Task, Value> {
    let resolved = store.resolve_id(id);
    let listed = match store.list(today, true) {
        Ok(listed) => listed,
        Err(error) => {
            return Err(tool_error(
                failure_code(&error),
                format!("The graph could not be read: {error}"),
            ));
        }
    };
    listed
        .into_iter()
        .find(|task| task.reference_id() == resolved)
        .ok_or_else(|| tool_error("stale", format!("No task with id {id}; list tasks again")))
}

/// The target of a status-changing call: the task as the graph holds it now, and the status the
/// caller says it read.
///
/// Every write this server makes to a task's status is compare-and-set, and this is the read half.
/// Two agents that both list the same `TODO` both hold `expected_status: "TODO"`, and only the one
/// whose call still sees `TODO` writes.
fn addressed_task(
    store: &mut TaskStore,
    today: NaiveDate,
    args: &Value,
) -> Result<(String, Task, TaskMarker), Value> {
    let id =
        required_string(args, "task_id").map_err(|error| tool_error("invalid_arguments", error))?;
    let expected = required_string(args, "expected_status")
        .map_err(|error| tool_error("invalid_arguments", error))
        .and_then(|word| {
            TaskMarker::parse_dsl(word.trim()).ok_or_else(|| {
                tool_error(
                    "invalid_arguments",
                    format!("{word} is not a status marker; expected a Logseq marker such as TODO"),
                )
            })
        })?;
    let task = fresh_task(store, &id, today)?;
    Ok((id, task, expected))
}

/// Whether the task still carries the status the call was written against.
///
/// Compared as the app compares statuses: the spellings `status_group` folds together (`WAIT` and
/// `WAITING`, `CANCELED` and `CANCELLED`) are one status, because Logseq treats them as one and an
/// alias is not a state change. Everything else has to be the same marker, read from the graph at
/// the moment of the write rather than from the caller's snapshot.
fn still_holds(task: &Task, expected: TaskMarker) -> bool {
    status_group(task.status) == status_group(expected)
}

/// The graph no longer holds the status the call was written against, so nothing is written.
///
/// `current_status` is what the graph holds and `expected_status` what the call asked to act on, so
/// a caller can tell a lost race from a wrong call without listing again — and retrying the same
/// arguments fails the same way by design, which is what keeps two agents off one task.
fn conflict_state(task: &Task, expected: TaskMarker) -> Value {
    tool_error_with(
        "conflict_state",
        format!(
            "{} is {}, not {}; list the task again before changing it",
            task.reference_id(),
            task.status.as_str(),
            expected.as_str()
        ),
        json!({
            "id": task.reference_id(),
            "current_status": task.status.as_str(),
            "expected_status": expected.as_str(),
        }),
    )
}

/// The status the graph holds for `id`, read back after a write.
fn stored_status(store: &mut TaskStore, id: &str, today: NaiveDate) -> Option<TaskMarker> {
    store
        .list(today, true)
        .ok()?
        .into_iter()
        .find(|task| task.reference_id() == id)
        .map(|task| task.status)
}

fn find_task<'a>(tasks: &'a [Task], id: &str) -> Option<(usize, &'a Task)> {
    tasks
        .iter()
        .enumerate()
        .find(|(_, task)| task.reference_id() == id)
}

/// Execute one tool call and return one `tools/call` result as a JSON string.
pub fn execute(
    store: &mut TaskStore,
    tasks: &[Task],
    today: NaiveDate,
    horizon: Horizon,
    name: &str,
    args: &Value,
) -> String {
    execute_result(store, tasks, today, horizon, name, args).to_string()
}

/// Execute one tool call and return its structured `tools/call` result.
pub fn execute_result(
    store: &mut TaskStore,
    tasks: &[Task],
    today: NaiveDate,
    horizon: Horizon,
    name: &str,
    args: &Value,
) -> Value {
    match name {
        "list_current_tasks" => match strings(args, "keywords") {
            Err(error) => tool_error("invalid_arguments", error),
            Ok(keywords) => ok(json!(
                current(tasks, today, horizon, &keywords)
                    .into_iter()
                    .map(|index| task_fields(&tasks[index], today, horizon))
                    .collect::<Vec<_>>()
            )),
        },
        "list_page_tasks" => {
            let page = match required_string(args, "page") {
                Ok(page) => page,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let include_done = flag(args, "include_done");
            let indices: Vec<usize> = tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| active(task, include_done) && page_match(task, &page))
                .map(|(index, _)| index)
                .collect();
            let hierarchy = task_hierarchy(tasks, &indices);
            let rows: Vec<Value> = indices
                .into_iter()
                .map(|index| {
                    let mut row = task_fields(&tasks[index], today, horizon);
                    row["depth"] =
                        json!(hierarchy.get(&index).map(|entry| entry.depth).unwrap_or(0));
                    row
                })
                .collect();
            ok(json!(rows))
        }
        "search_tasks" => match strings(args, "keywords") {
            Err(error) => tool_error("invalid_arguments", error),
            Ok(keywords) if keywords.is_empty() => {
                tool_error("invalid_arguments", "keywords is required")
            }
            Ok(keywords) => {
                let include_done = flag(args, "include_done");
                let rows: Vec<Value> = tasks
                    .iter()
                    .filter(|task| active(task, include_done))
                    .filter_map(|task| {
                        let text = haystack(task);
                        matches(&text, &keywords).then(|| {
                            let mut row = task_fields(task, today, horizon);
                            row["snippet"] = json!(snippet(&text));
                            row
                        })
                    })
                    .collect();
                ok(json!(rows))
            }
        },
        "search_pages" => match strings(args, "keywords") {
            Err(error) => tool_error("invalid_arguments", error),
            Ok(keywords) if keywords.is_empty() => {
                tool_error("invalid_arguments", "keywords is required")
            }
            Ok(keywords) => {
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .min(100) as usize;
                let pages = match store.pages() {
                    Ok(pages) => pages,
                    // A read failure is classified like a write one: `busy` is worth retrying, and
                    // anything else is not this caller's to fix.
                    Err(error) => {
                        return tool_error(
                            failure_code(&error),
                            format!("The graph could not be read: {error}"),
                        );
                    }
                };
                let include_backlinks = flag(args, "include_backlinks");
                let rows: Vec<Value> = pages
                    .into_iter()
                    .filter(|page| {
                        matches(&page.name, &keywords)
                            || page
                                .journal_date
                                .is_some_and(|day| matches(&day.to_string(), &keywords))
                    })
                    .take(limit)
                    .map(|page| {
                        let mut row = json!({
                            "name": page.name,
                            "journal_date": page.journal_date.map(|day| day.to_string()),
                            "block_count": page.block_count,
                        });
                        if include_backlinks {
                            let backlinks = store
                                .backlinks(&page.name)
                                .unwrap_or_default()
                                .into_iter()
                                .take(3)
                                .map(|link| json!({ "page": link.page, "text": link.text }))
                                .collect::<Vec<_>>();
                            row["backlinks"] = json!(backlinks);
                        }
                        row
                    })
                    .collect();
                ok(json!(rows))
            }
        },
        "get_task_context" => {
            let id = match required_string(args, "task_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let resolved = store.resolve_id(&id);
            let Some((_, task)) = find_task(tasks, &resolved) else {
                return tool_error("not_found", format!("No task with id {id}"));
            };
            let mut row = task_fields(task, today, horizon);
            row["ancestors"] = json!(task.ancestors());
            row["outline"] = json!(
                task.outline()
                    .iter()
                    .map(|entry| {
                        json!({
                            "text": entry.bullet().text(),
                            "level": entry.bullet().level(),
                            "task_id": entry.task().and_then(|child| {
                                tasks
                                    .iter()
                                    .find(|other| other.id() == child)
                                    .map(Task::reference_id)
                            }),
                        })
                    })
                    .collect::<Vec<_>>()
            );
            row["tags"] = json!(task.tags().iter().map(|tag| &tag.name).collect::<Vec<_>>());
            if flag(args, "include_references") {
                row["references"] = json!(references(store, task));
            }
            if flag(args, "include_backlinks") {
                row["backlinks"] = json!(
                    store
                        .backlinks(task.page())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|link| json!({ "page": link.page, "text": link.text }))
                        .collect::<Vec<_>>()
                );
            }
            if flag(args, "include_siblings") {
                row["siblings"] = json!(
                    tasks
                        .iter()
                        .filter(|other| other.page() == task.page() && other.id() != task.id())
                        .map(|other| {
                            json!({
                                "id": other.reference_id(),
                                "title": other.title_text(),
                                "status": other.status.as_str(),
                            })
                        })
                        .collect::<Vec<_>>()
                );
            }
            ok(row)
        }
        "append_progress" => {
            if let Some(error) = retired_op_id(args) {
                return error;
            }
            let id = match required_string(args, "task_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let text = match required_string(args, "text") {
                Ok(text) => text,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            if text.contains('\n') || text.contains('\r') {
                return tool_error("invalid_text", "Progress text must be one line.");
            }
            if let Err(result) =
                guard_write(store, &id, args, |store| fresh_anchor(store, &id, today))
            {
                return result;
            }
            match store.append_child(&id, &text, today) {
                Ok(append) => ok(json!({
                    "id": append.id,
                    "parent_id": append.parent_id,
                    "task_id": id,
                })),
                Err(error) => bullet_failure(error),
            }
        }
        "start_task" => {
            let (id, task, expected) = match addressed_task(store, today, args) {
                Ok(addressed) => addressed,
                Err(result) => return result,
            };
            if !still_holds(&task, expected) {
                return conflict_state(&task, expected);
            }
            // Only TODO has a start step here. LATER and NOW stay the user's other workflow, so
            // this tool never turns one into the other, and a started task answers unchanged
            // instead of being flipped back.
            if task.status == TaskMarker::Doing {
                return ok(json!({
                    "id": task.reference_id(),
                    "status": task.status.as_str(),
                    "changed": false,
                }));
            }
            if task.status != TaskMarker::Todo {
                return tool_error_with(
                    "wrong_status",
                    format!(
                        "start_task moves TODO to DOING; {} is {}",
                        task.reference_id(),
                        task.status.as_str()
                    ),
                    json!({
                        "id": task.reference_id(),
                        "current_status": task.status.as_str(),
                    }),
                );
            }
            if let Err(result) = guard_write(store, &id, args, |_| Ok(task.reference_id())) {
                return result;
            }
            match store.edit(&task, Change::Status(TaskMarker::Doing)) {
                Ok(_) => {
                    let current = store
                        .refresh_reference(&task, today)
                        .unwrap_or_else(|_| task.reference_id());
                    if let Err(result) = rekey_after_write(store, &id, &current) {
                        return result;
                    }
                    let id = current;
                    let status = stored_status(store, &id, today).unwrap_or(TaskMarker::Doing);
                    ok(json!({
                        "id": id,
                        "status": status.as_str(),
                        "previous_status": task.status.as_str(),
                        "changed": true,
                    }))
                }
                Err(error) => write_failure(error),
            }
        }
        "create_task" => {
            if let Some(error) = retired_op_id(args) {
                return error;
            }
            let title = match required_string(args, "title") {
                Ok(title) => title,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let page = args
                .get("page")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|page| !page.is_empty());
            let parent_id = args
                .get("parent_task_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty());
            // Exactly one place: naming both would leave this tool choosing for the caller.
            let target = match (page, parent_id) {
                (Some(_), Some(_)) => {
                    return tool_error(
                        "invalid_arguments",
                        "Pass a page or a parent_task_id, not both",
                    );
                }
                (None, None) => {
                    return tool_error(
                        "invalid_arguments",
                        "A page or a parent_task_id is required",
                    );
                }
                (Some(page), None) => {
                    // An absent section means the page's `todos` bullet; an explicit empty string
                    // or null means the page root.
                    let section = match args.get("section") {
                        None => Some("todos"),
                        Some(Value::Null) => None,
                        Some(Value::String(value)) => {
                            let value = value.trim();
                            (!value.is_empty()).then_some(value)
                        }
                        Some(_) => {
                            return tool_error("invalid_arguments", "section must be a string");
                        }
                    };
                    match NaiveDate::parse_from_str(page, "%Y-%m-%d") {
                        Ok(day) => match section {
                            Some(section) => NewTaskParent::JournalSection { date: day, section },
                            None => NewTaskParent::Journal(day),
                        },
                        Err(_) => match section {
                            Some(section) => NewTaskParent::Section { page, section },
                            None => NewTaskParent::Page(page),
                        },
                    }
                }
                (None, Some(id)) => {
                    if args.get("section").is_some() {
                        return tool_error(
                            "invalid_arguments",
                            "section applies only when page is named",
                        );
                    }
                    let resolved = store.resolve_id(id);
                    if find_task(tasks, &resolved).is_none() {
                        return tool_error("not_found", format!("No task with id {id}"));
                    }
                    NewTaskParent::Task(id)
                }
            };
            let marker = match args.get("status").and_then(Value::as_str) {
                None => TaskMarker::Todo,
                Some(word) => match TaskMarker::parse_dsl(word.trim()) {
                    Some(
                        marker @ (TaskMarker::Todo
                        | TaskMarker::Doing
                        | TaskMarker::Later
                        | TaskMarker::Now
                        | TaskMarker::Waiting
                        | TaskMarker::Wait),
                    ) => marker,
                    _ => {
                        return tool_error(
                            "invalid_arguments",
                            format!("{word} is not a status a new task can start in"),
                        );
                    }
                },
            };
            match store.create_task(target, &title, marker, today) {
                Ok(created) => ok(json!({
                    "id": created.id,
                    "page": created.page,
                    "parent_id": created.parent_id,
                    "status": marker.as_str(),
                    "section": created.section,
                })),
                Err(error) => {
                    if error.downcast_ref::<PartialCreate>().is_some() {
                        tool_error("partial", &error)
                    } else {
                        write_failure(error)
                    }
                }
            }
        }
        "complete_task" => {
            let (id, task, expected) = match addressed_task(store, today, args) {
                Ok(addressed) => addressed,
                Err(result) => return result,
            };
            if !still_holds(&task, expected) {
                return conflict_state(&task, expected);
            }
            // `Change::Complete` is the shortcut's toggle: on DONE it reopens, and on CANCELED it
            // revives. Both would be the opposite of what this tool promises, so neither is written.
            let group = status_group(task.status);
            if group == TaskMarker::Done {
                return ok(json!({
                    "id": task.reference_id(),
                    "status": task.status.as_str(),
                    "changed": false,
                }));
            }
            if group == TaskMarker::Canceled {
                return tool_error_with(
                    "wrong_status",
                    format!("{} is canceled, not completable", task.status.as_str()),
                    json!({
                        "id": task.reference_id(),
                        "current_status": task.status.as_str(),
                    }),
                );
            }
            if let Err(result) = guard_write(store, &id, args, |_| Ok(task.reference_id())) {
                return result;
            }
            match store.edit(&task, Change::Complete) {
                Ok(_) => {
                    let current = store
                        .refresh_reference(&task, today)
                        .unwrap_or_else(|_| task.reference_id());
                    if let Err(result) = rekey_after_write(store, &id, &current) {
                        return result;
                    }
                    let id = current;
                    // A repeating task is advanced to its next occurrence instead of being left
                    // DONE, so the answer reports what was stored rather than what was asked for.
                    let status = stored_status(store, &id, today).unwrap_or(TaskMarker::Done);
                    ok(json!({
                        "id": id,
                        "status": status.as_str(),
                        "previous_status": task.status.as_str(),
                        "changed": true,
                        "recurring": status != TaskMarker::Done,
                    }))
                }
                Err(error) => write_failure(error),
            }
        }
        "claim_task" => {
            let task_id = match required_string(args, "task_id") {
                Ok(task_id) => task_id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let actor_id = match required_string(args, "actor_id") {
                Ok(actor_id) => actor_id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let pid = match required_u32(args, "pid") {
                Ok(pid) => pid,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let worktree = match optional_string(args, "worktree") {
                Ok(worktree) => worktree,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let ttl_secs = match optional_u64(args, "ttl_sec") {
                Ok(ttl_secs) => ttl_secs.unwrap_or(DEFAULT_TTL_SECS),
                Err(error) => return tool_error("invalid_arguments", error),
            };
            // The same resolution `get_task_context` uses: the id against the list the read
            // returned, so a claim names a task the caller has actually seen.
            let resolved = store.resolve_id(&task_id);
            let Some((_, task)) = find_task(tasks, &resolved) else {
                return tool_error("not_found", format!("No task with id {task_id}"));
            };
            if status_group(task.status) == TaskMarker::Done {
                return tool_error_with(
                    "wrong_status",
                    format!(
                        "{} is DONE; a finished task cannot be claimed",
                        task.reference_id()
                    ),
                    json!({
                        "id": task.reference_id(),
                        "current_status": task.status.as_str(),
                    }),
                );
            }
            let mut sidecar = match graph_sidecar(store) {
                Ok(sidecar) => sidecar,
                Err(result) => return result,
            };
            let anchor = task.reference_id();
            match sidecar.claim(
                &task_id,
                &anchor,
                &actor_id,
                pid,
                worktree.as_deref(),
                ttl_secs,
                now_secs(),
            ) {
                Ok(lease) => ok(json!({
                    "lease_id": lease.lease_id,
                    "fencing_token": lease.fencing_token,
                    "task_id": lease.task_id,
                    "anchor": lease.anchor,
                    "expires_at": lease.expires_at,
                })),
                Err(error) => sidecar_failure(error),
            }
        }
        "heartbeat_task" => {
            let lease_id = match required_string(args, "lease_id") {
                Ok(lease_id) => lease_id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let token = match required_u64(args, "fencing_token") {
                Ok(token) => token,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let ttl_secs = match optional_u64(args, "ttl_sec") {
                Ok(ttl_secs) => ttl_secs.unwrap_or(DEFAULT_TTL_SECS),
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let mut sidecar = match graph_sidecar(store) {
                Ok(sidecar) => sidecar,
                Err(result) => return result,
            };
            match sidecar.heartbeat(&lease_id, token, ttl_secs, now_secs()) {
                Ok(lease) => ok(json!({
                    "lease_id": lease.lease_id,
                    "fencing_token": lease.fencing_token,
                    "expires_at": lease.expires_at,
                })),
                Err(error) => sidecar_failure(error),
            }
        }
        "release_task" => {
            let lease_id = match required_string(args, "lease_id") {
                Ok(lease_id) => lease_id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let token = match required_u64(args, "fencing_token") {
                Ok(token) => token,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let reason = match required_string(args, "reason") {
                Ok(reason) => reason,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let mut sidecar = match graph_sidecar(store) {
                Ok(sidecar) => sidecar,
                Err(result) => return result,
            };
            match sidecar.release(&lease_id, token, &reason, now_secs()) {
                Ok(()) => ok(json!({ "released": true })),
                Err(error) => sidecar_failure(error),
            }
        }
        other => tool_error("unknown_tool", format!("Unknown tool: {other}")),
    }
}

fn references(store: &mut TaskStore, task: &Task) -> Vec<Value> {
    let (page_refs, block_refs) = task.references();
    let outline: Vec<_> = task
        .outline()
        .iter()
        .map(|entry| logseq_graph::document::extract_links(entry.bullet().text()))
        .collect();
    let mut out: Vec<Value> = page_refs
        .iter()
        .chain(outline.iter().flat_map(|links| links.page_refs()))
        .map(|page| json!({ "kind": "page", "target": page }))
        .collect();
    for id in block_refs
        .iter()
        .chain(outline.iter().flat_map(|links| links.block_refs()))
    {
        let resolved = store.resolve_ref(id).unwrap_or_default();
        out.push(json!({ "kind": "block", "target": id, "resolved": resolved }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::calendar_buckets;
    use crate::tasks::DateKind;
    use crate::tasks::test_support::assert_no_app_properties;

    #[test]
    fn context_references_follow_the_visible_outline() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, _) = studio(
            &tmp,
            "- TODO Ship [[Main]]\n  owner:: [[HiddenProperty]]\n  - Note [[Visible]]\n    hidden:: [[OtherProperty]]\n    More text [[HiddenContinuation]]\n  - TODO Follow [[Nested]]\n    - Note [[NestedChild]]\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let task = tasks
            .iter()
            .find(|task| task.title.starts_with("Ship"))
            .unwrap();
        assert_eq!(
            references(&mut store, task),
            [
                json!({ "kind": "page", "target": "Main" }),
                json!({ "kind": "page", "target": "Visible" }),
                json!({ "kind": "page", "target": "Nested" }),
            ]
        );
    }

    /// A graph whose one page holds `body`, and the store that reads it.
    fn studio(tmp: &tempfile::TempDir, body: &str) -> (TaskStore, std::path::PathBuf) {
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(&file, body).unwrap();
        let store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        (store, file)
    }

    /// One `tools/call` against `store`, carrying the task snapshot the caller holds.
    fn call(
        store: &mut TaskStore,
        tasks: &[Task],
        today: NaiveDate,
        name: &str,
        args: Value,
    ) -> Value {
        let out = execute(store, tasks, today, Horizon::default(), name, &args);
        serde_json::from_str(&out).unwrap()
    }

    #[test]
    fn two_agents_that_read_the_same_status_cannot_both_start_a_task() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        // Both agents list the task while it is still TODO, and both act on that reading.
        let snapshot = store.list(today, true).unwrap();
        let args = json!({
            "task_id": "id:11111111-1111-4111-8111-111111111111",
            "expected_status": "TODO",
        });

        let first = call(&mut store, &snapshot, today, "start_task", args.clone());
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(first["structuredContent"]["changed"], true);
        assert_eq!(first["structuredContent"]["status"], "DOING");
        let after_first = std::fs::read(&file).unwrap();

        let second = call(&mut store, &snapshot, today, "start_task", args);
        assert_eq!(second["isError"], true, "{second}");
        let error = &second["structuredContent"]["error"];
        assert_eq!(error["code"], "conflict_state");
        assert_eq!(error["current_status"], "DOING");
        assert_eq!(error["expected_status"], "TODO");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            after_first,
            "the call that lost the race must not write a byte"
        );
    }

    #[test]
    fn two_agents_that_read_the_same_status_cannot_both_complete_a_task() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- DOING Ship MCP\n  id:: 22222222-2222-4222-8222-222222222222\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let snapshot = store.list(today, true).unwrap();
        let args = json!({
            "task_id": "id:22222222-2222-4222-8222-222222222222",
            "expected_status": "DOING",
        });

        let first = call(&mut store, &snapshot, today, "complete_task", args.clone());
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(first["structuredContent"]["status"], "DONE");
        let after_first = std::fs::read(&file).unwrap();

        let second = call(&mut store, &snapshot, today, "complete_task", args);
        assert_eq!(second["isError"], true, "{second}");
        let error = &second["structuredContent"]["error"];
        assert_eq!(error["code"], "conflict_state");
        assert_eq!(error["current_status"], "DONE");
        assert_eq!(error["expected_status"], "DOING");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            after_first,
            "the call that lost the race must not write a byte"
        );
    }

    #[test]
    fn a_completion_based_on_a_stale_reading_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        // One agent starts the task another agent still knows only as TODO.
        let snapshot = store.list(today, true).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";
        let started = call(
            &mut store,
            &snapshot,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], false, "{started}");
        let after_start = std::fs::read(&file).unwrap();

        // Finishing work it never saw started is not this agent's call, and the CAS says so.
        let completed = call(
            &mut store,
            &snapshot,
            today,
            "complete_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(completed["isError"], true, "{completed}");
        let error = &completed["structuredContent"]["error"];
        assert_eq!(error["code"], "conflict_state");
        assert_eq!(error["current_status"], "DOING");
        assert_eq!(error["expected_status"], "TODO");
        assert_eq!(std::fs::read(&file).unwrap(), after_start);
    }

    #[test]
    fn the_expected_status_is_read_as_a_logseq_marker_in_any_casing() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let snapshot = store.list(today, true).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";

        // The spelling a caller reads back is uppercase, and the one it writes is its own; both
        // name the same marker, which is the library's `TaskMarker::parse_dsl` rule.
        let started = call(
            &mut store,
            &snapshot,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": " todo " }),
        );
        assert_eq!(started["isError"], false, "{started}");
        assert_eq!(started["structuredContent"]["changed"], true);

        let completed = call(
            &mut store,
            &snapshot,
            today,
            "complete_task",
            json!({ "task_id": id, "expected_status": "Doing" }),
        );
        assert_eq!(completed["isError"], false, "{completed}");
        assert_eq!(completed["structuredContent"]["status"], "DONE");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Ship MCP")
        );
    }

    #[test]
    fn start_moves_only_todo_and_leaves_the_later_workflow_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- LATER Deferred work\n  id:: 33333333-3333-4333-8333-333333333333\n\
             - NOW Immediate work\n  id:: 44444444-4444-4444-8444-444444444444\n\
             - DONE Old work\n  id:: 55555555-5555-4555-8555-555555555555\n\
             - WAIT Blocked work\n  id:: 99999999-9999-4999-8999-999999999999\n\
             - DOING Started work\n  id:: aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let snapshot = store.list(today, true).unwrap();
        let before = std::fs::read(&file).unwrap();

        for (id, status) in [
            ("id:33333333-3333-4333-8333-333333333333", "LATER"),
            ("id:44444444-4444-4444-8444-444444444444", "NOW"),
            ("id:55555555-5555-4555-8555-555555555555", "DONE"),
        ] {
            let answer = call(
                &mut store,
                &snapshot,
                today,
                "start_task",
                json!({ "task_id": id, "expected_status": status }),
            );
            assert_eq!(answer["isError"], true, "{status}: {answer}");
            let error = &answer["structuredContent"]["error"];
            assert_eq!(error["code"], "wrong_status", "{status}: {answer}");
            assert_eq!(error["current_status"], status);
        }
        // A caller that re-read and re-sent the status it now sees is not punished for it: the
        // task is already where the tool would put it, so nothing is written.
        let same = call(
            &mut store,
            &snapshot,
            today,
            "start_task",
            json!({ "task_id": "id:aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "expected_status": "DOING" }),
        );
        assert_eq!(same["isError"], false, "{same}");
        assert_eq!(same["structuredContent"]["changed"], false);
        assert_eq!(same["structuredContent"]["status"], "DOING");

        // The alias spelling the app folds into one status is the same status, so this is the tool
        // refusing a workflow it has no step for, not a caller that lost a race.
        let blocked = call(
            &mut store,
            &snapshot,
            today,
            "start_task",
            json!({ "task_id": "id:99999999-9999-4999-8999-999999999999", "expected_status": "WAITING" }),
        );
        assert_eq!(blocked["isError"], true, "{blocked}");
        let error = &blocked["structuredContent"]["error"];
        assert_eq!(error["code"], "wrong_status");
        assert_eq!(error["current_status"], "WAIT");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "no workflow outside TODO is advanced"
        );
    }

    #[test]
    fn putting_a_task_back_is_not_on_the_surface() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- DOING Ship MCP\n  id:: 66666666-6666-4666-8666-666666666666\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let snapshot = store.list(today, true).unwrap();
        let before = std::fs::read(&file).unwrap();

        let answer = call(
            &mut store,
            &snapshot,
            today,
            "pause_task",
            json!({ "task_id": "id:66666666-6666-4666-8666-666666666666", "expected_status": "DOING" }),
        );

        assert_eq!(answer["isError"], true);
        assert_eq!(answer["structuredContent"]["error"]["code"], "unknown_tool");
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn a_status_write_requires_the_status_it_read() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let snapshot = store.list(today, true).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";
        let before = std::fs::read(&file).unwrap();

        for name in ["start_task", "complete_task"] {
            let missing = call(&mut store, &snapshot, today, name, json!({ "task_id": id }));
            assert_eq!(missing["isError"], true, "{name}: {missing}");
            assert_eq!(
                missing["structuredContent"]["error"]["code"],
                "invalid_arguments"
            );

            let unknown = call(
                &mut store,
                &snapshot,
                today,
                name,
                json!({ "task_id": id, "expected_status": "STARTED" }),
            );
            assert_eq!(unknown["isError"], true, "{name}: {unknown}");
            assert_eq!(
                unknown["structuredContent"]["error"]["code"],
                "invalid_arguments"
            );
        }
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn write_failures_carry_the_code_that_says_what_to_do_next() {
        // Re-read: the address the call held no longer names what it named.
        assert_eq!(
            failure_code(&anyhow::Error::new(WriteError::Edit(
                EditError::BlockNotFound
            ))),
            "stale"
        );
        assert_eq!(
            failure_code(&anyhow::Error::new(WriteError::RangeAcrossPages)),
            "write"
        );
        // Wait and retry: another writer held the graph lock for the whole budget.
        assert_eq!(
            failure_code(&anyhow::Error::new(WriteError::Lock(LockError::Busy {
                waited: std::time::Duration::from_millis(5),
            }))),
            "busy"
        );
        // A lock file that cannot be opened is not a race, so retrying cannot fix it.
        assert_eq!(
            failure_code(&anyhow::Error::new(WriteError::Lock(LockError::Io(
                std::io::Error::other("no lock file"),
            )))),
            "write"
        );
        assert_eq!(failure_code(&anyhow::anyhow!("the store refused")), "write");

        // A store layer that wraps the cause must not change the answer: looking only at the top of
        // the chain would report this as `write` and cost the caller the re-read it needed.
        let wrapped = anyhow::Error::new(WriteError::Edit(EditError::BlockNotFound))
            .context("the note tool wrapped it");
        assert_eq!(failure_code(&wrapped), "stale");
        assert_eq!(
            write_state(&wrapped)["write_state"],
            "unwritten",
            "the wrapped write still reports its own write state"
        );

        // A write can fail after the file was replaced, so the answer says whether the bytes may
        // already hold the new text instead of leaving the caller to infer it from the code.
        let refused = write_failure(anyhow::Error::new(WriteError::RangeAcrossPages));
        assert_eq!(refused["structuredContent"]["error"]["code"], "write");
        assert_eq!(
            refused["structuredContent"]["error"]["write_state"],
            "unwritten"
        );
        assert_eq!(refused["isError"], true);

        let overwritten = write_failure(anyhow::Error::new(WriteError::OverwrittenAfterWrite {
            page: "Tasks".into(),
            path: "pages/Tasks.md".into(),
        }));
        assert_eq!(overwritten["structuredContent"]["error"]["code"], "stale");
        assert_eq!(
            overwritten["structuredContent"]["error"]["write_state"],
            "file_changed"
        );
        assert_eq!(overwritten["isError"], true);
    }

    #[test]
    fn keyword_matching_folds_repo_separators() {
        let words = vec!["logseq-todo".to_owned()];
        assert!(matches("Logseq Todo", &words));
        assert!(!matches("Logseq Notes", &words));
        assert!(matches(
            "MCP stdio",
            &["mcp".to_owned(), "stdio".to_owned()]
        ));
    }

    #[test]
    fn tools_read_and_append_against_a_fixture_graph() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(&file, "- TODO [#A] Ship MCP #mcp\n  - first note\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let found: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            Horizon::default(),
            "search_tasks",
            &json!({ "keywords": ["mcp"] }),
        ))
        .unwrap();
        assert_eq!(found["isError"], false);
        let rows = found["structuredContent"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let id = rows[0]["id"].as_str().unwrap().to_owned();
        assert!(id.starts_with("ephemeral:"));

        let context: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            Horizon::default(),
            "get_task_context",
            &json!({ "task_id": id }),
        ))
        .unwrap();
        assert_eq!(context["isError"], false);
        assert_eq!(context["structuredContent"]["tags"][0], "mcp");
        assert_eq!(
            context["structuredContent"]["outline"][0]["text"],
            "first note"
        );
        assert!(context["structuredContent"].get("references").is_none());

        let args = json!({
            "task_id": id,
            "text": "halfway there",
        });
        let first: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            Horizon::default(),
            "append_progress",
            &args,
        ))
        .unwrap();
        assert_eq!(first["isError"], false);
        let again: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            Horizon::default(),
            "append_progress",
            &args,
        ))
        .unwrap();
        // The write leaves the parent's own text and its place among its siblings alone, so the
        // reference the caller already holds still names it: an agent can keep writing without
        // listing the page again (logseq-graph ADR-0019).
        assert_eq!(again["isError"], false);
        assert_ne!(
            first["structuredContent"]["id"],
            again["structuredContent"]["id"]
        );

        // A reference whose block is gone names nothing: the block that now stands in its place is
        // a different block, whatever it reads.
        std::fs::write(&file, "- TODO another task entirely\n").unwrap();
        let gone: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            Horizon::default(),
            "append_progress",
            &args,
        ))
        .unwrap();
        assert_eq!(gone["isError"], true);
        assert_eq!(gone["structuredContent"]["error"]["code"], "stale");
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("source::"), "{written}");
        assert!(!written.contains("op::"), "{written}");
    }

    #[test]
    fn a_retired_op_id_is_refused_before_anything_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        let original = "- TODO Ship MCP\n  id:: 55555555-5555-4555-8555-555555555555\n";
        std::fs::write(&file, original).unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        for (name, args) in [
            (
                "append_progress",
                json!({
                    "task_id": "id:55555555-5555-4555-8555-555555555555",
                    "text": "halfway there",
                    "op_id": "progress-1",
                }),
            ),
            (
                "create_task",
                json!({ "title": "Prepare release", "page": "Studio", "op_id": "release-prep" }),
            ),
        ] {
            let out: Value = serde_json::from_str(&execute(
                &mut store,
                &tasks,
                today,
                Horizon::default(),
                name,
                &args,
            ))
            .unwrap();
            assert_eq!(out["isError"], true, "{name}");
            assert_eq!(
                out["structuredContent"]["error"]["code"], "invalid_arguments",
                "{name}"
            );
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    }

    #[test]
    fn create_writes_to_a_page_a_journal_day_and_under_a_task() {
        fn call(store: &mut TaskStore, tasks: &[Task], today: NaiveDate, args: Value) -> Value {
            let out = execute(
                store,
                tasks,
                today,
                Horizon::default(),
                "create_task",
                &args,
            );
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::create_dir_all(root.join("journals")).unwrap();
        let page = root.join("pages/Studio.md");
        std::fs::write(
            &page,
            "- TODO Existing\n  id:: 44444444-4444-4444-8444-444444444444\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "New on the page", "page": "Studio" }),
        );
        assert_eq!(created["isError"], false);
        assert_eq!(created["structuredContent"]["status"], "TODO");
        assert_eq!(created["structuredContent"]["parent_id"], Value::Null);
        let text = std::fs::read_to_string(&page).unwrap();
        assert!(text.contains("TODO New on the page"));
        assert!(!text.contains("source::"), "{text}");
        assert!(!text.contains("op::"), "{text}");

        // The page name is the graph's own, and the file exists, once the day is written to.
        let journal = call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Journal task", "page": "2026-12-05", "status": "DOING" }),
        );
        assert_eq!(journal["isError"], false);
        let journal_page = journal["structuredContent"]["page"]
            .as_str()
            .unwrap()
            .to_owned();
        // The day is not named here: the graph's journal format decides the page name.
        let day = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        assert!(
            store
                .pages()
                .unwrap()
                .iter()
                .any(|page| page.journal_date == Some(day) && page.name == journal_page),
            "the created page maps back to the day it was asked for"
        );
        let written = std::fs::read_dir(root.join("journals"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                std::fs::read_to_string(entry.path())
                    .unwrap_or_default()
                    .contains("DOING Journal task")
            })
            .count();
        assert_eq!(written, 1, "the journal file holds the new task");

        let child = call(
            &mut store,
            &tasks,
            today,
            json!({
                "title": "Child task",
                "parent_task_id": "id:44444444-4444-4444-8444-444444444444",
            }),
        );
        assert_eq!(child["isError"], false);
        assert_eq!(
            child["structuredContent"]["parent_id"],
            "id:44444444-4444-4444-8444-444444444444"
        );
        assert!(std::fs::read_to_string(&page).unwrap().lines().any(|line| {
            line.trim_start().starts_with("- TODO Child task") && line.starts_with("  ")
        }));

        let both = call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Nowhere", "page": "Studio", "parent_task_id": "id:44444444-4444-4444-8444-444444444444" }),
        );
        assert_eq!(both["isError"], true);
        assert_eq!(
            both["structuredContent"]["error"]["code"],
            "invalid_arguments"
        );
    }

    /// One `create_task` call with the caller's arguments.
    fn create_call(store: &mut TaskStore, tasks: &[Task], today: NaiveDate, args: Value) -> Value {
        let out = execute(
            store,
            tasks,
            today,
            Horizon::default(),
            "create_task",
            &args,
        );
        serde_json::from_str(&out).unwrap()
    }

    /// The source line a created task landed on, indentation included.
    fn line_with(text: &str, needle: &str) -> String {
        text.lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} missing from:\n{text}"))
            .to_owned()
    }

    #[test]
    fn a_default_create_lands_under_the_page_todos_section() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- todos\n  - TODO Seeded\n- notes\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "New under todos", "page": "Studio" }),
        );
        assert_eq!(created["isError"], false, "{created}");
        assert_eq!(created["structuredContent"]["section"], "todos");
        assert_eq!(created["structuredContent"]["parent_id"], Value::Null);
        assert!(
            created["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );

        let text = std::fs::read_to_string(&file).unwrap();
        let line = line_with(&text, "TODO New under todos");
        assert!(
            line.starts_with("  "),
            "a section child is indented: {line}"
        );
        assert!(line_with(&text, "TODO Seeded").starts_with("  "));
        assert!(!text.contains("id::"), "{text}");
        assert!(!text.contains("source::"), "{text}");
        assert!(!text.contains("op::"), "{text}");
    }

    #[test]
    fn a_default_create_falls_back_to_the_page_root_without_a_todos_section() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- TODO Existing\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "New at root", "page": "Studio" }),
        );
        assert_eq!(created["isError"], false, "{created}");
        assert_eq!(created["structuredContent"]["section"], Value::Null);

        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            line_with(&text, "TODO New at root").starts_with("- TODO"),
            "no section bullet was created: {text}"
        );
    }

    #[test]
    fn an_explicit_section_targets_that_bullet_and_an_empty_one_forces_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- todos\n- backlog\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let backlog = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Backlog task", "page": "Studio", "section": "backlog" }),
        );
        assert_eq!(backlog["isError"], false, "{backlog}");
        assert_eq!(backlog["structuredContent"]["section"], "backlog");

        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<_> = text.lines().collect();
        let bullet = lines.iter().position(|line| *line == "- backlog").unwrap();
        let task = lines
            .iter()
            .position(|line| line.contains("TODO Backlog task"))
            .unwrap();
        assert!(task > bullet, "the task follows the backlog bullet: {text}");
        assert!(lines[task].starts_with("  "), "it is a child: {text}");

        let root = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Root task", "page": "Studio", "section": "" }),
        );
        assert_eq!(root["isError"], false, "{root}");
        assert_eq!(root["structuredContent"]["section"], Value::Null);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            line_with(&text, "TODO Root task").starts_with("- TODO"),
            "an empty section means the root even with todos present: {text}"
        );

        let null = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Null section task", "page": "Studio", "section": null }),
        );
        assert_eq!(null["isError"], false, "{null}");
        assert_eq!(null["structuredContent"]["section"], Value::Null);
        assert!(
            line_with(
                &std::fs::read_to_string(&file).unwrap(),
                "TODO Null section task"
            )
            .starts_with("- TODO")
        );
    }

    #[test]
    fn a_section_cannot_be_combined_with_a_parent_task() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- todos\n- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let before = std::fs::read(&file).unwrap();

        let refused = create_call(
            &mut store,
            &tasks,
            today,
            json!({
                "title": "Nowhere",
                "parent_task_id": "id:11111111-1111-4111-8111-111111111111",
                "section": "todos",
            }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(
            refused["structuredContent"]["error"]["code"],
            "invalid_arguments"
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn a_journal_day_uses_its_todos_section_or_falls_back_to_the_root() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let with_section = tempfile::tempdir().unwrap();
        let root = with_section.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::create_dir_all(root.join("journals")).unwrap();
        let journal = root.join("journals/2026_12_03.md");
        std::fs::write(&journal, "- todos\n  - TODO Seeded\n").unwrap();
        let mut store =
            TaskStore::open_at(&root, &with_section.path().join("index.sqlite")).unwrap();
        let tasks = store.list(today, true).unwrap();

        let under = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Journal under todos", "page": "2026-12-03" }),
        );
        assert_eq!(under["isError"], false, "{under}");
        assert_eq!(under["structuredContent"]["section"], "todos");
        let text = std::fs::read_to_string(&journal).unwrap();
        assert!(
            line_with(&text, "TODO Journal under todos").starts_with("  "),
            "the journal task is a child of its todos section: {text}"
        );

        let without_section = tempfile::tempdir().unwrap();
        let root = without_section.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::create_dir_all(root.join("journals")).unwrap();
        let journal = root.join("journals/2026_12_03.md");
        std::fs::write(&journal, "- TODO Existing journal task\n").unwrap();
        let mut store =
            TaskStore::open_at(&root, &without_section.path().join("index.sqlite")).unwrap();
        let tasks = store.list(today, true).unwrap();

        let at_root = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Journal at root", "page": "2026-12-03" }),
        );
        assert_eq!(at_root["isError"], false, "{at_root}");
        assert_eq!(at_root["structuredContent"]["section"], Value::Null);
        let text = std::fs::read_to_string(&journal).unwrap();
        assert!(
            line_with(&text, "TODO Journal at root").starts_with("- TODO"),
            "no section bullet was created on the journal: {text}"
        );
    }

    #[test]
    fn a_section_with_a_property_line_still_matches_its_first_line() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- todos\n  collapsed:: true\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = create_call(
            &mut store,
            &tasks,
            today,
            json!({ "title": "Under a folded section", "page": "Studio" }),
        );
        assert_eq!(created["isError"], false, "{created}");
        assert_eq!(created["structuredContent"]["section"], "todos");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            line_with(&text, "TODO Under a folded section").starts_with("  "),
            "the first line names the section, not its properties: {text}"
        );
    }

    #[test]
    fn complete_marks_a_task_done_without_reopening_or_reviving() {
        fn call(
            store: &mut TaskStore,
            today: NaiveDate,
            name: &str,
            id: &str,
            expected: &str,
        ) -> Value {
            let tasks = store.list(today, false).unwrap();
            let out = execute(
                store,
                &tasks,
                today,
                Horizon::default(),
                name,
                &json!({ "task_id": id, "expected_status": expected }),
            );
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- DOING Ship MCP\n  id:: 22222222-2222-4222-8222-222222222222\n\
             - CANCELED Dropped work\n  id:: 33333333-3333-4333-8333-333333333333\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let id = "id:22222222-2222-4222-8222-222222222222";

        let done = call(&mut store, today, "complete_task", id, "DOING");
        assert_eq!(done["isError"], false);
        assert_eq!(done["structuredContent"]["status"], "DONE");
        assert_eq!(done["structuredContent"]["previous_status"], "DOING");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Ship MCP")
        );

        // A second call still names the status it read, which the graph no longer holds: it is a
        // conflict, not a reopen.
        let again = call(&mut store, today, "complete_task", id, "DOING");
        assert_eq!(again["isError"], true, "{again}");
        assert_eq!(
            again["structuredContent"]["error"]["code"],
            "conflict_state"
        );
        let settled = call(&mut store, today, "complete_task", id, "DONE");
        assert_eq!(settled["isError"], false);
        assert_eq!(settled["structuredContent"]["changed"], false);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Ship MCP"),
            "completing a done task must not reopen it"
        );

        let canceled = call(
            &mut store,
            today,
            "complete_task",
            "id:33333333-3333-4333-8333-333333333333",
            "CANCELED",
        );
        assert_eq!(canceled["isError"], true);
        assert_eq!(
            canceled["structuredContent"]["error"]["code"],
            "wrong_status"
        );
        assert_eq!(
            canceled["structuredContent"]["error"]["current_status"],
            "CANCELED"
        );
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("CANCELED Dropped work"),
            "a canceled task must not be revived"
        );
    }

    #[test]
    fn status_tools_answer_with_the_id_the_task_has_after_the_write() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        // No `id::`, so the task is named by an ephemeral selector the write itself replaces.
        std::fs::write(&file, "- TODO Idless task\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = tasks[0].reference_id();

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], false);
        assert_eq!(started["structuredContent"]["status"], "DOING");
        let answer = started["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // The first reference still names the same task after the write moved its selector: the
        // alias has to point at the current one, not at the one before it.
        let completed = call(
            &mut store,
            &tasks,
            today,
            "complete_task",
            json!({ "task_id": id, "expected_status": "DOING" }),
        );
        assert_eq!(completed["isError"], false, "{completed}");
        assert_eq!(completed["structuredContent"]["status"], "DONE");

        // The id the first answer carried is usable straight away too, through the same stale
        // snapshot, and a task already done is left alone rather than reopened.
        let settled = call(
            &mut store,
            &tasks,
            today,
            "complete_task",
            json!({ "task_id": answer, "expected_status": "DONE" }),
        );
        assert_eq!(settled["isError"], false, "{settled}");
        assert_eq!(settled["structuredContent"]["changed"], false);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Idless task")
        );
    }

    #[test]
    fn a_stale_snapshot_cannot_overwrite_a_newer_status() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        let task = "- TODO Ship MCP\n  id:: 55555555-5555-4555-8555-555555555555\n";
        std::fs::write(&file, task).unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        // The snapshot the call arrives with still says TODO.
        let tasks = store.list(today, true).unwrap();

        // Logseq finishes it behind the app's back before the watcher reports the change.
        std::fs::write(
            &file,
            "- DONE Ship MCP\n  id:: 55555555-5555-4555-8555-555555555555\n",
        )
        .unwrap();

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": "id:55555555-5555-4555-8555-555555555555", "expected_status": "TODO" }),
        );

        assert_eq!(
            started["isError"], true,
            "the status the caller read is gone"
        );
        let error = &started["structuredContent"]["error"];
        assert_eq!(error["code"], "conflict_state");
        assert_eq!(error["current_status"], "DONE");
        assert_eq!(error["expected_status"], "TODO");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Ship MCP"),
            "the newer marker on disk must survive"
        );
    }

    #[test]
    fn a_deleted_task_does_not_hand_its_place_to_the_next_one() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        let alpha = "id:77777777-7777-4777-8777-777777777777";
        std::fs::write(
            &file,
            "- TODO Alpha\n  id:: 77777777-7777-4777-8777-777777777777\n- TODO Beta\n  id:: 88888888-8888-4888-8888-888888888888\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        // Alpha is deleted in Logseq and Beta moves into its position.
        std::fs::write(
            &file,
            "- TODO Beta\n  id:: 88888888-8888-4888-8888-888888888888\n",
        )
        .unwrap();

        // A reference the graph does not hold is an expired one, whether the block that carried it
        // was deleted or the id was never minted: the caller has to list again.
        let unknown = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": "ephemeral:none", "expected_status": "TODO" }),
        );
        assert_eq!(unknown["isError"], true);
        assert_eq!(unknown["structuredContent"]["error"]["code"], "stale");

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": alpha, "expected_status": "TODO" }),
        );

        assert_eq!(started["isError"], true, "the task is gone");
        assert_eq!(started["structuredContent"]["error"]["code"], "stale");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Beta"),
            "the task that moved up must not be edited"
        );
    }

    #[test]
    fn a_created_task_can_be_started_with_the_id_it_answers_with() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(root.join("pages/Studio.md"), "- TODO Existing\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Fresh task", "page": "Studio" }),
        );
        let id = created["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            id.starts_with("ephemeral:"),
            "an ephemeral task reference, not a durable block id: {id}"
        );

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], false, "{started}");
        assert_eq!(started["structuredContent"]["status"], "DOING");
    }

    #[test]
    fn completing_a_repeating_task_answers_with_the_occurrence_that_was_stored() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- DOING Water the plants\n  id:: 66666666-6666-4666-8666-666666666666\n  SCHEDULED: <2026-12-01 Tue +1w>\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let done = call(
            &mut store,
            &tasks,
            today,
            "complete_task",
            json!({ "task_id": "id:66666666-6666-4666-8666-666666666666", "expected_status": "DOING" }),
        );

        assert_eq!(done["isError"], false);
        assert_eq!(done["structuredContent"]["recurring"], true);
        assert_eq!(
            done["structuredContent"]["status"], "TODO",
            "a repeater advances instead of finishing"
        );
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("2026-12-08")
        );
    }

    #[test]
    fn a_page_that_only_exists_as_a_link_gets_its_file_before_the_task() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, Horizon::default(), name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(
            root.join("pages/Studio.md"),
            "- TODO Link out\n  - see [[Launch Plan]]\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let created = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "First step", "page": "Launch Plan" }),
        );

        assert_eq!(created["isError"], false, "{created}");
        assert_eq!(created["structuredContent"]["page"], "Launch Plan");
        let text = std::fs::read_to_string(root.join("pages/Launch Plan.md")).unwrap();
        assert!(text.contains("TODO First step"));
    }

    #[test]
    fn page_lookup_matches_journal_days_by_date_and_pages_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::create_dir_all(root.join("journals")).unwrap();
        std::fs::write(root.join("journals/2026_12_03.md"), "- TODO Journal task\n").unwrap();
        std::fs::write(
            root.join("pages/Logseq Todo.md"),
            "- TODO Named page task\n",
        )
        .unwrap();
        std::fs::write(
            root.join("pages/Notes 2026-12-03 retro.md"),
            "- TODO Unrelated title task\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let titles = |store: &mut TaskStore, page: &str| -> Vec<String> {
            let result: Value = serde_json::from_str(&execute(
                store,
                &tasks,
                today,
                Horizon::default(),
                "list_page_tasks",
                &json!({ "page": page }),
            ))
            .unwrap();
            result["structuredContent"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["title"].as_str().unwrap().to_owned())
                .collect()
        };

        assert_eq!(titles(&mut store, "2026-12-03"), ["Journal task"]);
        assert_eq!(titles(&mut store, "logseq-todo"), ["Named page task"]);
        assert!(titles(&mut store, "Logseq").is_empty());
    }

    #[test]
    fn a_marker_only_progress_note_is_refused_before_anything_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";

        // A marker line would become a task once it is a block of its own, and no tool here could
        // then take it back, so it is refused before any byte is written.
        for marker in ["TODO", "DONE", "DOING"] {
            let refused = call(
                &mut store,
                &tasks,
                today,
                "append_progress",
                json!({ "task_id": id, "text": marker }),
            );
            assert_eq!(refused["isError"], true, "{marker}: {refused}");
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 2);

        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "Checks passed" }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("- Checks passed")
        );
    }

    /// Claim `id` as `actor`, the way a client starts a write session.
    fn claim(
        store: &mut TaskStore,
        tasks: &[Task],
        today: NaiveDate,
        id: &str,
        actor: &str,
    ) -> Value {
        call(
            store,
            tasks,
            today,
            "claim_task",
            json!({
                "task_id": id,
                "actor_id": actor,
                "pid": std::process::id(),
            }),
        )
    }

    #[test]
    fn a_live_lease_keeps_a_second_claim_out_and_nothing_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";
        let before = std::fs::read(&file).unwrap();

        let first = claim(&mut store, &tasks, today, id, "agent-a");
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(first["structuredContent"]["fencing_token"], 1);
        assert_eq!(first["structuredContent"]["task_id"], id);
        assert_eq!(first["structuredContent"]["anchor"], id);

        let second = claim(&mut store, &tasks, today, id, "agent-b");
        assert_eq!(second["isError"], true, "{second}");
        let error = &second["structuredContent"]["error"];
        assert_eq!(error["code"], "lease_held");
        assert!(
            error["expires_at"].as_u64().unwrap() > crate::sidecar::now_secs(),
            "the refusal says when the lease ends: {second}"
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "a claim never writes Markdown"
        );
    }

    #[test]
    fn a_write_without_a_token_is_refused_while_the_task_is_leased() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 22222222-2222-4222-8222-222222222222\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = "id:22222222-2222-4222-8222-222222222222";
        let first = claim(&mut store, &tasks, today, id, "agent-a");
        assert_eq!(first["isError"], false, "{first}");
        let before = std::fs::read(&file).unwrap();

        let refused = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "unclaimed note" }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(refused["structuredContent"]["error"]["code"], "lease_held");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "an unleased write must not append a byte"
        );

        // The same write carrying the token is what the lease is for.
        let allowed = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "claimed note", "fencing_token": 1 }),
        );
        assert_eq!(allowed["isError"], false, "{allowed}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("- claimed note")
        );
    }

    #[test]
    fn a_stale_fencing_token_is_refused_before_the_note_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 33333333-3333-4333-8333-333333333333\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = "id:33333333-3333-4333-8333-333333333333";
        let first = claim(&mut store, &tasks, today, id, "agent-a");
        assert_eq!(first["isError"], false, "{first}");
        let lease_id = first["structuredContent"]["lease_id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Hand the lease over: the counter advances, so the first token is late from here on.
        let released = call(
            &mut store,
            &tasks,
            today,
            "release_task",
            json!({ "lease_id": &lease_id, "fencing_token": 1, "reason": "hand-off" }),
        );
        assert_eq!(released["isError"], false, "{released}");
        assert_eq!(released["structuredContent"]["released"], true);
        let second = claim(&mut store, &tasks, today, id, "agent-b");
        assert_eq!(second["isError"], false, "{second}");
        assert_eq!(second["structuredContent"]["fencing_token"], 2);
        let before = std::fs::read(&file).unwrap();

        let refused = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "late note", "fencing_token": 1 }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        let error = &refused["structuredContent"]["error"];
        assert_eq!(error["code"], "fencing_rejected");
        assert_eq!(error["current"], 2);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "a stale token must not append a byte"
        );
    }

    #[test]
    fn a_heartbeat_extends_the_lease_and_release_frees_it_for_the_next_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 44444444-4444-4444-8444-444444444444\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = "id:44444444-4444-4444-8444-444444444444";
        let first = claim(&mut store, &tasks, today, id, "agent-a");
        assert_eq!(first["isError"], false, "{first}");
        let lease_id = first["structuredContent"]["lease_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let claimed_expiry = first["structuredContent"]["expires_at"].as_u64().unwrap();
        let before = std::fs::read(&file).unwrap();

        let beat = call(
            &mut store,
            &tasks,
            today,
            "heartbeat_task",
            json!({ "lease_id": &lease_id, "fencing_token": 1, "ttl_sec": 600 }),
        );
        assert_eq!(beat["isError"], false, "{beat}");
        assert_eq!(beat["structuredContent"]["lease_id"], lease_id);
        assert_eq!(beat["structuredContent"]["fencing_token"], 1);
        assert!(
            beat["structuredContent"]["expires_at"].as_u64().unwrap() > claimed_expiry,
            "a heartbeat extends the same lease: {beat}"
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "a heartbeat touches only the sidecar"
        );

        let released = call(
            &mut store,
            &tasks,
            today,
            "release_task",
            json!({ "lease_id": &lease_id, "fencing_token": 1, "reason": "done" }),
        );
        assert_eq!(released["isError"], false, "{released}");
        let next = claim(&mut store, &tasks, today, id, "agent-b");
        assert_eq!(next["isError"], false, "{next}");
        assert_eq!(
            next["structuredContent"]["fencing_token"], 2,
            "the counter advances across release"
        );
    }

    #[test]
    fn a_rewritten_task_loses_its_anchor_before_the_note_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        // No `id::`: the task is named by a projection-scoped reference, which a rewrite destroys.
        let (mut store, file) = studio(&tmp, "- TODO Ship MCP\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = tasks[0].reference_id();
        assert!(id.starts_with("ephemeral:"), "{id}");
        let claimed = claim(&mut store, &tasks, today, &id, "agent-a");
        assert_eq!(claimed["isError"], false, "{claimed}");

        // A person rewrites the block in Logseq: the reference the lease was taken under is gone.
        std::fs::write(&file, "- TODO Ship MCP, rewritten\n").unwrap();
        let rewritten = std::fs::read(&file).unwrap();
        let refused = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": &id, "text": "late note", "fencing_token": 1 }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(
            refused["structuredContent"]["error"]["code"],
            "anchor_missing"
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            rewritten,
            "an anchor that no longer matches must not append a byte"
        );
    }

    #[test]
    fn a_token_sent_without_a_lease_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship MCP\n  id:: 55555555-5555-4555-8555-555555555555\n",
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        // Nothing was claimed, so the graph behaves exactly as it did before leases existed.
        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({
                "task_id": "id:55555555-5555-4555-8555-555555555555",
                "text": "plain note",
                "fencing_token": 7,
            }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("- plain note")
        );
    }

    #[test]
    fn a_status_write_moves_the_lease_to_the_new_reference() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, _file) = studio(&tmp, "- TODO Ship MCP\n");
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let old = tasks[0].reference_id();

        let first = claim(&mut store, &tasks, today, &old, "agent-a");
        let token = first["structuredContent"]["fencing_token"]
            .as_u64()
            .unwrap();
        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({
                "task_id": old,
                "expected_status": "TODO",
                "fencing_token": token,
            }),
        );
        assert_eq!(started["isError"], false, "{started}");
        let current = started["structuredContent"]["id"].as_str().unwrap();
        assert_ne!(current, old, "an idless task must get a new reference");

        let tasks = store.list(today, true).unwrap();
        let second = claim(&mut store, &tasks, today, current, "agent-b");
        assert_eq!(second["structuredContent"]["error"]["code"], "lease_held");

        let note = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({
                "task_id": current,
                "text": "still owned",
                "fencing_token": token,
            }),
        );
        assert_eq!(note["isError"], false, "{note}");
    }

    /// Every Markdown file under `root` must be free of the app's own bookkeeping properties.
    #[test]
    fn an_idless_graph_supports_the_full_mcp_workflow_without_writing_any_property() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(
            &tmp,
            "- TODO Ship no UID\n  SCHEDULED: <2026-12-03 Thu>\n  - Draft\n",
        );
        let root = store.root().to_owned();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let listed = call(&mut store, &tasks, today, "list_current_tasks", json!({}));
        assert_eq!(listed["isError"], false, "{listed}");
        let id = listed["structuredContent"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(id.starts_with("ephemeral:"), "{id}");

        let context = call(
            &mut store,
            &tasks,
            today,
            "get_task_context",
            json!({ "task_id": id }),
        );
        assert_eq!(context["isError"], false, "{context}");
        assert_eq!(context["structuredContent"]["outline"][0]["text"], "Draft");

        let first = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "First note" }),
        );
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(first["structuredContent"]["parent_id"], id);
        assert!(
            first["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );
        assert_no_app_properties(&root);

        // Creating at the page root, on a journal day and under an idless parent all answer with
        // an ephemeral reference and leave the graph free of every app property.
        let page_task = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Created on page", "page": "Studio" }),
        );
        assert_eq!(page_task["isError"], false, "{page_task}");
        assert_eq!(page_task["structuredContent"]["section"], Value::Null);
        assert!(
            page_task["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );
        assert_no_app_properties(&root);

        let journal_task = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Created on journal", "page": "2026-12-03" }),
        );
        assert_eq!(journal_task["isError"], false, "{journal_task}");
        assert!(
            journal_task["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );
        assert_no_app_properties(&root);

        let child = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Follow up", "parent_task_id": id }),
        );
        assert_eq!(child["isError"], false, "{child}");
        assert_eq!(child["structuredContent"]["parent_id"], id);
        assert_no_app_properties(&root);

        // Starting the idless task rotates its ephemeral reference; the old spelling stays
        // usable through the recorded remap and answers with the new reference's spelling.
        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], false, "{started}");
        let current = started["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(current.starts_with("ephemeral:"), "{current}");
        assert_ne!(current, id);
        assert_eq!(started["structuredContent"]["status"], "DOING");

        for (label, task_id) in [
            ("old reference", id.as_str()),
            ("new reference", current.as_str()),
        ] {
            let appended = call(
                &mut store,
                &tasks,
                today,
                "append_progress",
                json!({ "task_id": task_id, "text": format!("Note via {label}") }),
            );
            assert_eq!(appended["isError"], false, "{appended}");
            assert_eq!(appended["structuredContent"]["parent_id"], current);
            assert_no_app_properties(&root);
        }

        let completed = call(
            &mut store,
            &tasks,
            today,
            "complete_task",
            json!({ "task_id": current, "expected_status": "DOING" }),
        );
        assert_eq!(completed["isError"], false, "{completed}");
        assert_eq!(completed["structuredContent"]["status"], "DONE");
        assert!(
            completed["structuredContent"]["id"]
                .as_str()
                .unwrap()
                .starts_with("ephemeral:")
        );
        assert_no_app_properties(&root);

        let content = std::fs::read_to_string(&file).unwrap();
        assert!(content.contains("- DONE Ship no UID"), "{content}");
        let listed_again = store.list(today, true).unwrap();
        for task in &listed_again {
            assert!(task.id().as_ref().starts_with("block:"));
            assert!(task.reference_id().starts_with("ephemeral:"));
        }

        // A task created on a journal day is dated by that day and read by Today and the calendar;
        // a task created on a page has no journal date and is not a Today task.
        let index = |title: &str| {
            listed_again
                .iter()
                .position(|task| task.title == title)
                .unwrap()
        };
        let page_task = &listed_again[index("Created on page")];
        assert_eq!(page_task.page(), "Studio");
        assert_eq!(page_task.journal_date(), None);
        assert!(!View::Today.includes(page_task, today, Horizon::default()));
        assert_eq!(page_task.calendar_dates().collect::<Vec<_>>(), []);
        let journal_task = &listed_again[index("Created on journal")];
        assert_eq!(journal_task.journal_date(), Some(today));
        assert!(journal_task.page() != page_task.page());
        assert!(View::Today.includes(journal_task, today, Horizon::default()));
        assert_eq!(
            journal_task.calendar_dates().collect::<Vec<_>>(),
            [(today, DateKind::Written)]
        );
        let buckets = calendar_buckets(listed_again.iter().enumerate());
        assert!(
            buckets[&today].contains(&(index("Created on journal"), DateKind::Written)),
            "{buckets:?}"
        );
    }

    #[test]
    fn idless_references_expire_safely_on_rewrite_and_index_rebuild() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- TODO Ship no UID\n- TODO Neighbour\n");
        let root = store.root().to_owned();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = tasks[0].reference_id();
        let neighbour = tasks[1].reference_id();
        assert!(id.starts_with("ephemeral:"));
        assert!(neighbour.starts_with("ephemeral:"));

        // A person rewrites the block in Logseq: its own text changed, so the reference expires.
        let rewritten = "- TODO Ship no UID, rewritten by Logseq\n- TODO Neighbour\n";
        std::fs::write(&file, rewritten).unwrap();
        let before_write = std::fs::read(&file).unwrap();
        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "late note" }),
        );
        assert_eq!(appended["isError"], true, "{appended}");
        assert_eq!(appended["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), before_write);

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], true, "{started}");
        assert_eq!(started["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), before_write);

        let child = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Stale child", "parent_task_id": id }),
        );
        assert_eq!(child["isError"], true, "{child}");
        assert_eq!(child["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), before_write);

        let fresh = store.list(today, true).unwrap();
        let context = call(
            &mut store,
            &fresh,
            today,
            "get_task_context",
            json!({ "task_id": id }),
        );
        assert_eq!(context["isError"], true, "{context}");
        assert_eq!(context["structuredContent"]["error"]["code"], "not_found");
        assert!(
            fresh.iter().any(|task| task.reference_id() == neighbour),
            "an untouched neighbour keeps its reference"
        );

        // Rebuilding the index mints new projection-scoped ids: every old reference expires and
        // a write through one is refused without touching the file.
        drop(store);
        let mut rebuilt =
            TaskStore::open_at(&root, &tmp.path().join("fresh-index.sqlite")).unwrap();
        let fresh = rebuilt.list(today, true).unwrap();
        for old in tasks.iter().map(Task::reference_id) {
            assert!(fresh.iter().all(|task| task.reference_id() != old));
            let refused = call(
                &mut rebuilt,
                &fresh,
                today,
                "append_progress",
                json!({ "task_id": old, "text": "after rebuild" }),
            );
            assert_eq!(refused["isError"], true, "{refused}");
            assert_eq!(refused["structuredContent"]["error"]["code"], "stale");
        }
        assert_eq!(std::fs::read(&file).unwrap(), before_write);
        assert_no_app_properties(&root);
    }

    #[test]
    fn an_idless_task_can_be_leased_and_heartbeated_without_touching_markdown() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- TODO Ship no UID\n");
        let root = store.root().to_owned();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = tasks[0].reference_id();
        assert!(id.starts_with("ephemeral:"));
        let before = std::fs::read(&file).unwrap();

        let first = claim(&mut store, &tasks, today, &id, "agent-a");
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(first["structuredContent"]["task_id"], id);
        assert_eq!(first["structuredContent"]["anchor"], id);
        let lease_id = first["structuredContent"]["lease_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let refused = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "unleased note" }),
        );
        assert_eq!(refused["structuredContent"]["error"]["code"], "lease_held");
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let beat = call(
            &mut store,
            &tasks,
            today,
            "heartbeat_task",
            json!({ "lease_id": &lease_id, "fencing_token": 1, "ttl_sec": 600 }),
        );
        assert_eq!(beat["isError"], false, "{beat}");
        assert_eq!(beat["structuredContent"]["fencing_token"], 1);
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let released = call(
            &mut store,
            &tasks,
            today,
            "release_task",
            json!({ "lease_id": &lease_id, "fencing_token": 1, "reason": "done" }),
        );
        assert_eq!(released["isError"], false, "{released}");
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let second = claim(&mut store, &tasks, today, &id, "agent-b");
        assert_eq!(second["isError"], false, "{second}");
        assert_eq!(second["structuredContent"]["fencing_token"], 2);
        let note = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "claimed note", "fencing_token": 2 }),
        );
        assert_eq!(note["isError"], false, "{note}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("- claimed note"),
            "the token-2 write must land in the graph"
        );
        assert_no_app_properties(&root);

        // Rewriting the block under the live lease makes the anchor miss before any byte lands.
        let rewritten = "- TODO Ship no UID, edited\n";
        std::fs::write(&file, rewritten).unwrap();
        let late = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "late note", "fencing_token": 2 }),
        );
        assert_eq!(late["isError"], true, "{late}");
        assert_eq!(late["structuredContent"]["error"]["code"], "anchor_missing");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), rewritten);
    }

    #[test]
    fn repeating_a_create_or_append_writes_a_second_block_instead_of_replaying_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- TODO Existing\n");
        let root = store.root().to_owned();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let create_args = json!({ "title": "Retry me", "page": "Studio" });
        let first = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            create_args.clone(),
        );
        let second = call(&mut store, &tasks, today, "create_task", create_args);
        assert_eq!(first["isError"], false, "{first}");
        assert_eq!(second["isError"], false, "{second}");
        let first_id = first["structuredContent"]["id"].as_str().unwrap();
        let second_id = second["structuredContent"]["id"].as_str().unwrap();
        assert!(first_id.starts_with("ephemeral:"), "{first_id}");
        assert!(second_id.starts_with("ephemeral:"), "{second_id}");
        assert_ne!(first_id, second_id);

        let content = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            content
                .lines()
                .filter(|line| line.contains("TODO Retry me"))
                .count(),
            2,
            "a retried create must add a second block:\n{content}"
        );
        let listed = store.list(today, true).unwrap();
        let retried: Vec<_> = listed
            .iter()
            .filter(|task| task.title == "Retry me")
            .collect();
        assert_eq!(retried.len(), 2);
        assert_ne!(retried[0].id(), retried[1].id());
        assert_ne!(retried[0].reference_id(), retried[1].reference_id());

        let existing = listed.iter().find(|task| task.title == "Existing").unwrap();
        let existing_id = existing.reference_id();
        let append_args = json!({ "task_id": existing_id, "text": "Repeated progress" });
        let first_note = call(
            &mut store,
            &listed,
            today,
            "append_progress",
            append_args.clone(),
        );
        let second_note = call(&mut store, &listed, today, "append_progress", append_args);
        assert_eq!(first_note["isError"], false, "{first_note}");
        assert_eq!(second_note["isError"], false, "{second_note}");
        assert_ne!(
            first_note["structuredContent"]["id"],
            second_note["structuredContent"]["id"]
        );
        let content = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            content
                .lines()
                .filter(|line| line.trim() == "- Repeated progress")
                .count(),
            2,
            "a retried append must add a second note:\n{content}"
        );
        let listed = store.list(today, true).unwrap();
        let existing = listed.iter().find(|task| task.title == "Existing").unwrap();
        assert_eq!(existing.outline().len(), 2);
        assert!(
            existing
                .outline()
                .iter()
                .all(|entry| entry.bullet().text() == "Repeated progress")
        );
        assert_no_app_properties(&root);
    }

    #[test]
    fn a_title_edit_expires_an_idless_reference_for_mcp_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut store, file) = studio(&tmp, "- TODO Rename me\n- TODO Neighbour\n");
        let root = store.root().to_owned();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let id = tasks[0].reference_id();
        assert!(id.starts_with("ephemeral:"));

        store
            .edit(&tasks[0], Change::Title("Renamed".into()))
            .unwrap();
        let edited = std::fs::read(&file).unwrap();

        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({ "task_id": id, "text": "late note" }),
        );
        assert_eq!(appended["isError"], true, "{appended}");
        assert_eq!(appended["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), edited);

        let child = call(
            &mut store,
            &tasks,
            today,
            "create_task",
            json!({ "title": "Stale child", "parent_task_id": id }),
        );
        assert_eq!(child["isError"], true, "{child}");
        assert_eq!(child["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), edited);

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": id, "expected_status": "TODO" }),
        );
        assert_eq!(started["isError"], true, "{started}");
        assert_eq!(started["structuredContent"]["error"]["code"], "stale");
        assert_eq!(std::fs::read(&file).unwrap(), edited);

        let fresh = store.list(today, true).unwrap();
        let context = call(
            &mut store,
            &fresh,
            today,
            "get_task_context",
            json!({ "task_id": id }),
        );
        assert_eq!(context["isError"], true, "{context}");
        assert_eq!(context["structuredContent"]["error"]["code"], "not_found");
        assert!(
            fresh.iter().any(
                |task| task.title == "Renamed" && task.reference_id().starts_with("ephemeral:")
            )
        );
        assert_no_app_properties(&root);
    }
}
