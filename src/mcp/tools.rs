//! Tool execution over the app's loaded task model and its single-writer store.

use chrono::NaiveDate;
use logseq_graph::domain::{PlanningKind, TaskMarker, page_name_key};
use serde_json::{Value, json};

use crate::{
    presentation::{task_hierarchy, work_status},
    tasks::{
        BulletEditError, Change, NewTaskParent, PartialCreate, Task, TaskStore, View, status_group,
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
    let data = json!({ "error": { "code": code, "message": message.to_string() } });
    let text = serde_json::to_string(&data).unwrap_or_default();
    json!({
        "resultType": "complete",
        "content": [{ "type": "text", "text": text }],
        "structuredContent": data,
        "isError": true,
    })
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

/// Whether the failure is the graph refusing a write whose page moved on.
///
/// The refusal can sit anywhere in the error chain: a writer that adds context keeps the cause, and
/// a caller acts on the reason, not on which layer wrapped it.
fn is_stale_write(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<logseq_graph::engine::WriteError>()
            .is_some()
    })
}

/// The code a bullet write failure answers with, so the caller can act on it.
fn bullet_error_code(error: &anyhow::Error) -> &'static str {
    match error.downcast_ref::<BulletEditError>() {
        Some(BulletEditError::NotFound) => "not_found",
        Some(BulletEditError::Ambiguous(_)) => "ambiguous",
        Some(BulletEditError::IsTask) => "wrong_target",
        Some(BulletEditError::Multiline) => "multiline",
        Some(BulletEditError::InvalidText) => "invalid_arguments",
        Some(BulletEditError::Stale) => "stale",
        None => match error.downcast_ref::<crate::tasks::TaskEditError>() {
            Some(crate::tasks::TaskEditError::Stale) => "stale",
            Some(crate::tasks::TaskEditError::InvalidTitle) => "invalid_arguments",
            Some(crate::tasks::TaskEditError::Metadata) => "wrong_target",
            None if is_stale_write(error) => "stale",
            None => "write",
        },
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

fn task_fields(task: &Task, today: NaiveDate) -> Value {
    let views: Vec<_> = [View::Today, View::Overdue]
        .into_iter()
        .filter(|view| view.includes(task, today))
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

fn current(tasks: &[Task], today: NaiveDate, keywords: &[String]) -> Vec<usize> {
    (0..tasks.len())
        .filter(|&index| {
            let task = &tasks[index];
            (View::Today.includes(task, today) || View::Overdue.includes(task, today))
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
fn fresh_task(store: &mut TaskStore, id: &str, today: NaiveDate) -> Result<Task, String> {
    let resolved = store.resolve_id(id);
    store
        .list(today, true)
        .unwrap_or_default()
        .into_iter()
        .find(|task| task.reference_id() == resolved)
        .ok_or_else(|| "stale".to_owned())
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
    name: &str,
    args: &Value,
) -> String {
    serde_json::to_string(&execute_tool(store, tasks, today, name, args)).unwrap_or_default()
}

fn execute_tool(
    store: &mut TaskStore,
    tasks: &[Task],
    today: NaiveDate,
    name: &str,
    args: &Value,
) -> Value {
    match name {
        "list_current_tasks" => match strings(args, "keywords") {
            Err(error) => tool_error("invalid_arguments", error),
            Ok(keywords) => ok(json!(
                current(tasks, today, &keywords)
                    .into_iter()
                    .map(|index| task_fields(&tasks[index], today))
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
                    let mut row = task_fields(&tasks[index], today);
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
                            let mut row = task_fields(task, today);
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
                    Err(error) => return tool_error("graph", error),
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
            let mut row = task_fields(task, today);
            row["ancestors"] = json!(task.ancestors());
            row["outline"] = json!(
                task.outline()
                    .iter()
                    .map(|entry| {
                        let mut item = json!({
                            "text": entry.bullet().text(),
                            "level": entry.bullet().level(),
                            "task_id": entry.task().and_then(|child| {
                                tasks
                                    .iter()
                                    .find(|other| other.id() == child)
                                    .map(Task::reference_id)
                            }),
                        });
                        if let Some(block_id) = entry.block_id() {
                            item["block_id"] = json!(block_id);
                            if !entry.is_multiline() {
                                item["version"] = json!(entry.version());
                            }
                        }
                        if entry.is_multiline() {
                            item["multiline"] = json!(true);
                        }
                        item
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
            match store.append_child(&id, &text, today) {
                Ok(append) => ok(json!({
                    "id": append.id,
                    "version": append.version,
                    "parent_id": append.parent_id,
                    "task_id": id,
                })),
                Err(error) => tool_error(bullet_error_code(&error), error),
            }
        }
        "get_bullet" => {
            let id = match required_string(args, "block_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            match store.get_bullet(&id) {
                Ok(bullet) => {
                    let mut row = json!({
                        "block_id": bullet.block_id,
                        "page": bullet.page,
                        "text": bullet.text,
                        "is_task": bullet.is_task,
                        "multiline": bullet.multiline,
                    });
                    // Task text belongs to the task tools, so a task gets no note write token.
                    if !bullet.is_task {
                        row["version"] = json!(bullet.version);
                    }
                    ok(row)
                }
                Err(error) => tool_error(bullet_error_code(&error), error),
            }
        }
        "edit_bullet" => {
            let id = match required_string(args, "block_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let version = match required_string(args, "version") {
                Ok(version) => version,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let text = match required_string(args, "text") {
                Ok(text) => text,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            match store.edit_bullet(&id, &version, &text) {
                // The edited block's own text changed, so its reference is a new one; answering with
                // the one the caller sent would hand back a handle that already expired.
                Ok((block_id, version)) => ok(json!({
                    "block_id": block_id,
                    "version": version,
                    "text": text.trim(),
                })),
                Err(error) => tool_error(bullet_error_code(&error), error),
            }
        }
        "delete_bullet" => {
            let id = match required_string(args, "block_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let version = match required_string(args, "version") {
                Ok(version) => version,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            match store.delete_bullet(&id, &version) {
                Ok(page) => ok(json!({ "block_id": id, "page": page, "deleted": true })),
                Err(error) => tool_error(bullet_error_code(&error), error),
            }
        }
        "start_task" | "pause_task" => {
            let id = match required_string(args, "task_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let task = match fresh_task(store, &id, today) {
                Ok(task) => task,
                Err(code) => {
                    return tool_error(&code, format!("No task with id {id}; list tasks again"));
                }
            };
            let current = task.status;
            // The app's own start/pause shortcut is one toggle; the two tools are its directions.
            let Some(next) = work_status(current) else {
                return tool_error(
                    "wrong_status",
                    format!("{} has no start or pause step", current.as_str()),
                );
            };
            let starts = name == "start_task";
            let forward = matches!(next, TaskMarker::Doing | TaskMarker::Now);
            if starts != forward {
                return ok(json!({
                    "id": task.reference_id(),
                    "status": current.as_str(),
                    "changed": false,
                }));
            }
            match store.edit(&task, Change::Status(next)) {
                Ok(_) => {
                    let id = store
                        .refresh_reference(&task, today)
                        .unwrap_or_else(|_| task.reference_id());
                    let status = stored_status(store, &id, today).unwrap_or(next);
                    ok(json!({
                        "id": id,
                        "status": status.as_str(),
                        "previous_status": current.as_str(),
                        "changed": true,
                    }))
                }
                Err(error) => tool_error(bullet_error_code(&error), error),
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
                (Some(page), None) => match NaiveDate::parse_from_str(page, "%Y-%m-%d") {
                    Ok(day) => NewTaskParent::Journal(day),
                    Err(_) => NewTaskParent::Page(page),
                },
                (None, Some(id)) => {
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
                })),
                Err(error) => {
                    let code = if error.downcast_ref::<PartialCreate>().is_some() {
                        "partial"
                    } else {
                        bullet_error_code(&error)
                    };
                    tool_error(code, error)
                }
            }
        }
        "complete_task" => {
            let id = match required_string(args, "task_id") {
                Ok(id) => id,
                Err(error) => return tool_error("invalid_arguments", error),
            };
            let task = match fresh_task(store, &id, today) {
                Ok(task) => task,
                Err(code) => {
                    return tool_error(&code, format!("No task with id {id}; list tasks again"));
                }
            };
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
                return tool_error(
                    "wrong_status",
                    format!("{} is canceled, not completable", task.status.as_str()),
                );
            }
            match store.edit(&task, Change::Complete) {
                Ok(_) => {
                    let id = store
                        .refresh_reference(&task, today)
                        .unwrap_or_else(|_| task.reference_id());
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
                Err(error) => tool_error(bullet_error_code(&error), error),
            }
        }
        other => tool_error("unknown_tool", format!("Unknown tool: {other}")),
    }
}

fn references(store: &mut TaskStore, task: &Task) -> Vec<Value> {
    use logseq_graph::document::PageFacts;

    let mut page_refs = Vec::new();
    let mut block_refs = Vec::new();
    for text in std::iter::once(task.block_text())
        .chain(task.outline().iter().map(|entry| entry.bullet().text()))
    {
        let source = format!("- {}\n", text.replace('\n', "\n  "));
        let facts = PageFacts::extract(&logseq_graph::document::PageDocument::parse(&source));
        if let Some(block) = facts.blocks().first() {
            let links = block.content_links();
            page_refs.extend(links.page_refs().iter().cloned());
            block_refs.extend(links.block_refs().iter().cloned());
        }
    }
    let mut out: Vec<Value> = page_refs
        .into_iter()
        .map(|page| json!({ "kind": "page", "target": page }))
        .collect();
    for id in block_refs {
        let resolved = store.resolve_ref(&id).unwrap_or_default();
        out.push(json!({ "kind": "block", "target": id, "resolved": resolved }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "append_progress",
            &args,
        ))
        .unwrap();
        assert_eq!(first["isError"], false);
        let again: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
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
    fn a_note_answers_a_reference_that_still_works_after_the_write() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(root.join("pages/Studio.md"), "- TODO Ship MCP\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();
        let task_id = tasks[0].reference_id();

        let appended: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            "append_progress",
            &json!({ "task_id": task_id, "text": "first note" }),
        ))
        .unwrap();
        assert_eq!(appended["isError"], false);
        let note = appended["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let parent = appended["structuredContent"]["parent_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(note.starts_with("ephemeral:"));

        // A read hands out the note's reference too, so a caller that lost it can address the note
        // again without a write. The listing the tool answers from is the one it was given, so a
        // caller that wants the note lists again.
        let listed = store.list(today, true).unwrap();
        let page: Value = serde_json::from_str(&execute(
            &mut store,
            &listed,
            today,
            "get_task_context",
            &json!({ "task_id": task_id }),
        ))
        .unwrap();
        assert_eq!(page["isError"], false);
        let outline = page["structuredContent"]["outline"].as_array().unwrap();
        assert_eq!(outline[0]["block_id"], note.as_str());

        // The parent reference a write answered still names the parent: writing a child does not
        // change the parent's own text.
        let second: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            "append_progress",
            &json!({ "task_id": parent, "text": "second note" }),
        ))
        .unwrap();
        assert_eq!(second["isError"], false);

        // Editing a note changes its own text, so it answers the reference it now has.
        let version = outline[0]["version"].as_str().unwrap().to_owned();
        let edited: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            &json!({ "block_id": note, "version": version, "text": "first note, edited" }),
        ))
        .unwrap();
        assert_eq!(edited["isError"], false);
        let fresh = edited["structuredContent"]["block_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(fresh, note, "the edit rotated the note's id");
        let edited_again: Value = serde_json::from_str(&execute(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            &json!({
                "block_id": fresh,
                "version": edited["structuredContent"]["version"],
                "text": "first note, edited twice"
            }),
        ))
        .unwrap();
        assert_eq!(edited_again["isError"], false);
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
            let out: Value =
                serde_json::from_str(&execute(&mut store, &tasks, today, name, &args)).unwrap();
            assert_eq!(out["isError"], true, "{name}");
            assert_eq!(
                out["structuredContent"]["error"]["code"], "invalid_arguments",
                "{name}"
            );
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    }

    #[test]
    fn start_and_pause_are_one_toggle_in_two_directions() {
        fn call(store: &mut TaskStore, today: NaiveDate, name: &str, id: &str) -> Value {
            let tasks = store.list(today, false).unwrap();
            let out = execute(store, &tasks, today, name, &json!({ "task_id": id }));
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Ship MCP\n  id:: 11111111-1111-4111-8111-111111111111\n- DONE Old work\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let id = "id:11111111-1111-4111-8111-111111111111";

        let started = call(&mut store, today, "start_task", id);
        assert_eq!(started["isError"], false);
        assert_eq!(started["structuredContent"]["status"], "DOING");
        assert_eq!(started["structuredContent"]["changed"], true);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DOING Ship MCP")
        );

        let again = call(&mut store, today, "start_task", id);
        assert_eq!(again["isError"], false);
        assert_eq!(again["structuredContent"]["changed"], false);
        assert_eq!(again["structuredContent"]["status"], "DOING");

        let paused = call(&mut store, today, "pause_task", id);
        assert_eq!(paused["structuredContent"]["status"], "TODO");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Ship MCP")
        );

        let missing = call(&mut store, today, "start_task", "ephemeral:none");
        assert_eq!(missing["isError"], true);
        // A reference the graph does not hold is an expired one: the caller has to list again.
        assert_eq!(missing["structuredContent"]["error"]["code"], "stale");
        let unfinished = store.list(today, true).unwrap();
        let done_id = unfinished
            .iter()
            .find(|task| task.title_text() == "Old work")
            .map(Task::reference_id)
            .unwrap();
        let refused = call(&mut store, today, "start_task", &done_id);
        assert_eq!(refused["isError"], true);
        assert_eq!(
            refused["structuredContent"]["error"]["code"],
            "wrong_status"
        );
    }

    #[test]
    fn create_writes_to_a_page_a_journal_day_and_under_a_task() {
        fn call(store: &mut TaskStore, tasks: &[Task], today: NaiveDate, args: Value) -> Value {
            let out = execute(store, tasks, today, "create_task", &args);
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

    #[test]
    fn complete_marks_a_task_done_without_reopening_or_reviving() {
        fn call(store: &mut TaskStore, today: NaiveDate, name: &str, id: &str) -> Value {
            let tasks = store.list(today, false).unwrap();
            let out = execute(store, &tasks, today, name, &json!({ "task_id": id }));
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

        let done = call(&mut store, today, "complete_task", id);
        assert_eq!(done["isError"], false);
        assert_eq!(done["structuredContent"]["status"], "DONE");
        assert_eq!(done["structuredContent"]["previous_status"], "DOING");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("DONE Ship MCP")
        );

        let again = call(&mut store, today, "complete_task", id);
        assert_eq!(again["isError"], false);
        assert_eq!(again["structuredContent"]["changed"], false);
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
        );
        assert_eq!(canceled["isError"], true);
        assert_eq!(
            canceled["structuredContent"]["error"]["code"],
            "wrong_status"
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
            let out = execute(store, tasks, today, name, &args);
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
            json!({ "task_id": id }),
        );
        assert_eq!(started["isError"], false);
        assert_eq!(started["structuredContent"]["status"], "DOING");
        let answer = started["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // The answer must be usable straight away, through the stale snapshot passed in.
        let paused = call(
            &mut store,
            &tasks,
            today,
            "pause_task",
            json!({ "task_id": answer }),
        );
        assert_eq!(paused["isError"], false, "{paused}");
        assert_eq!(paused["structuredContent"]["status"], "TODO");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Idless task")
        );

        // The first reference still names the same task after two writes moved its selector: the
        // alias has to point at the current one, not at the intermediate one.
        let completed = call(
            &mut store,
            &tasks,
            today,
            "complete_task",
            json!({ "task_id": id }),
        );
        assert_eq!(completed["isError"], false, "{completed}");
        assert_eq!(completed["structuredContent"]["status"], "DONE");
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
            let out = execute(store, tasks, today, name, &args);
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
            json!({ "task_id": "id:55555555-5555-4555-8555-555555555555" }),
        );

        assert_eq!(started["isError"], true, "a done task has no start step");
        assert_eq!(
            started["structuredContent"]["error"]["code"],
            "wrong_status"
        );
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
            let out = execute(store, tasks, today, name, &args);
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

        let started = call(
            &mut store,
            &tasks,
            today,
            "start_task",
            json!({ "task_id": alpha }),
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
            let out = execute(store, tasks, today, name, &args);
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
            json!({ "task_id": id }),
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
            let out = execute(store, tasks, today, name, &args);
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
            json!({ "task_id": "id:66666666-6666-4666-8666-666666666666" }),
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
            let out = execute(store, tasks, today, name, &args);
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
    fn editing_a_note_bullet_keeps_its_id_and_children() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n  - old note\n    id:: 22222222-2222-4222-8222-222222222222\n    - grandchild\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let context = call(
            &mut store,
            &tasks,
            today,
            "get_task_context",
            json!({ "task_id": "id:11111111-1111-4111-8111-111111111111" }),
        );
        let note = &context["structuredContent"]["outline"][0];
        assert_eq!(note["block_id"], "id:22222222-2222-4222-8222-222222222222");
        let version = note["version"].as_str().unwrap().to_owned();

        let edited = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": "id:22222222-2222-4222-8222-222222222222",
                "version": version,
                "text": "new note",
            }),
        );

        assert_eq!(edited["isError"], false, "{edited}");
        assert_ne!(
            edited["structuredContent"]["version"].as_str(),
            Some(version.as_str()),
            "editing advances the version token"
        );
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("new note"), "{text}");
        assert!(!text.contains("old note"), "{text}");
        assert!(
            text.contains("grandchild"),
            "children survive an edit: {text}"
        );
        assert!(
            text.contains("22222222-2222-4222-8222-222222222222"),
            "the block keeps its id: {text}"
        );
    }

    #[test]
    fn an_appended_note_can_be_edited_through_its_ephemeral_id() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({
                "task_id": "id:11111111-1111-4111-8111-111111111111",
                "text": "first draft",
            }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        let block_id = appended["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let version = appended["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(block_id.starts_with("ephemeral:"), "{block_id}");

        let edited = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({ "block_id": block_id, "version": version, "text": "second draft" }),
        );

        // The write replaces the page's bytes, so the answer must be read from the new revision
        // instead of reporting the caller's own edit as a conflict.
        assert_eq!(edited["isError"], false, "{edited}");
        assert_ne!(
            edited["structuredContent"]["version"].as_str(),
            Some(version.as_str()),
            "editing advances the version token"
        );
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("second draft"), "{text}");
        assert!(!text.contains("first draft"), "{text}");
        assert!(!text.contains("id:: 2222"), "{text}");
    }

    #[test]
    fn deleting_a_note_bullet_lifts_its_children() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n  - old note\n    id:: 22222222-2222-4222-8222-222222222222\n    - grandchild\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let context = call(
            &mut store,
            &tasks,
            today,
            "get_task_context",
            json!({ "task_id": "id:11111111-1111-4111-8111-111111111111" }),
        );
        let version = context["structuredContent"]["outline"][0]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let deleted = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": "id:22222222-2222-4222-8222-222222222222",
                "version": version,
            }),
        );

        assert_eq!(deleted["isError"], false, "{deleted}");
        assert_eq!(deleted["structuredContent"]["page"], "Studio");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("old note"), "{text}");
        assert!(
            !text.contains("22222222-2222-4222-8222-222222222222"),
            "the block is gone: {text}"
        );
        assert!(text.contains("grandchild"), "children move up: {text}");
    }

    #[test]
    fn a_task_bullet_is_not_a_note_target() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n- TODO\n  id:: 33333333-3333-4333-8333-333333333333\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        for target in [
            "id:11111111-1111-4111-8111-111111111111",
            "id:33333333-3333-4333-8333-333333333333",
        ] {
            let refused = call(
                &mut store,
                &tasks,
                today,
                "edit_bullet",
                json!({
                    "block_id": target,
                    "version": "any",
                    "text": "renamed",
                }),
            );

            assert_eq!(refused["isError"], true, "{target}: {refused}");
            assert_eq!(
                refused["structuredContent"]["error"]["code"], "wrong_target",
                "a task is not a note: {target}"
            );
        }
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Parent")
        );
    }

    #[test]
    fn note_edit_and_delete_refuse_stale_versions_after_external_change() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({
                "task_id": "id:11111111-1111-4111-8111-111111111111",
                "text": "Review passed",
            }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        let block_id = appended["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let old_version = appended["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        // Simulate Logseq modifying the note after the caller last read it.
        let edited_by_user = std::fs::read_to_string(&file)
            .unwrap()
            .replace("Review passed", "Review failed; keep the details");
        std::fs::write(&file, edited_by_user).unwrap();

        let stale_edit = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": block_id,
                "version": old_version,
                "text": "Overwritten by assistant",
            }),
        );
        assert_eq!(stale_edit["isError"], true, "{stale_edit}");
        assert_eq!(stale_edit["structuredContent"]["error"]["code"], "stale");

        let stale_delete = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": block_id,
                "version": old_version,
            }),
        );
        assert_eq!(stale_delete["isError"], true, "{stale_delete}");
        assert_eq!(stale_delete["structuredContent"]["error"]["code"], "stale");

        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(
            on_disk.contains("Review failed; keep the details"),
            "newer user edit must survive: {on_disk}"
        );
    }

    #[test]
    fn marker_only_note_edit_is_refused_and_never_creates_an_untitled_task() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n  - old note\n    id:: 22222222-2222-4222-8222-222222222222\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let context = call(
            &mut store,
            &tasks,
            today,
            "get_task_context",
            json!({ "task_id": "id:11111111-1111-4111-8111-111111111111" }),
        );
        let version = context["structuredContent"]["outline"][0]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        for marker in ["TODO", "DONE", "DOING"] {
            let refused = call(
                &mut store,
                &tasks,
                today,
                "edit_bullet",
                json!({
                    "block_id": "id:22222222-2222-4222-8222-222222222222",
                    "version": version,
                    "text": marker,
                }),
            );
            assert_eq!(refused["isError"], true, "{marker}: {refused}");
            assert_eq!(
                refused["structuredContent"]["error"]["code"], "invalid_arguments",
                "{marker}: {refused}"
            );
        }

        let listed = store.list(today, true).unwrap();
        assert_eq!(listed.len(), 1, "no untitled task should be indexed");
        assert_eq!(listed[0].title, "Parent");
        assert!(std::fs::read_to_string(&file).unwrap().contains("old note"));
    }

    #[test]
    fn marker_only_progress_append_is_refused_and_valid_progress_can_be_edited_and_deleted() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        for marker in ["TODO", "DONE", "DOING"] {
            let refused = call(
                &mut store,
                &tasks,
                today,
                "append_progress",
                json!({
                    "task_id": "id:11111111-1111-4111-8111-111111111111",
                    "text": marker,
                }),
            );
            assert_eq!(refused["isError"], true, "{marker}: {refused}");
        }
        assert_eq!(store.list(today, true).unwrap().len(), 1);

        let appended = call(
            &mut store,
            &tasks,
            today,
            "append_progress",
            json!({
                "task_id": "id:11111111-1111-4111-8111-111111111111",
                "text": "Checks passed",
            }),
        );
        assert_eq!(appended["isError"], false, "{appended}");
        let id = appended["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let version = appended["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let edited = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": id,
                "version": version,
                "text": "Checks passed after rebase",
            }),
        );
        assert_eq!(edited["isError"], false, "{edited}");
        // The edit changed the note's own text, so it answers the reference the note has now; the
        // one the append answered no longer names it.
        let new_id = edited["structuredContent"]["block_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let new_version = edited["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let deleted = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": new_id,
                "version": new_version,
            }),
        );
        assert_eq!(deleted["isError"], false, "{deleted}");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(!on_disk.contains("Checks passed"), "{on_disk}");
    }

    #[test]
    fn multiline_note_omits_outline_version_and_refuses_single_line_edit() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(
            &file,
            "- TODO Parent\n  id:: 11111111-1111-4111-8111-111111111111\n  - Build pased\n    Keep artifacts for audit\n    id:: 22222222-2222-4222-8222-222222222222\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let context = call(
            &mut store,
            &tasks,
            today,
            "get_task_context",
            json!({ "task_id": "id:11111111-1111-4111-8111-111111111111" }),
        );
        let entry = &context["structuredContent"]["outline"][0];
        assert_eq!(entry["block_id"], "id:22222222-2222-4222-8222-222222222222");
        assert_eq!(entry["multiline"], true);
        assert!(
            entry.get("version").is_none(),
            "multiline preview must not hand out a write token: {entry}"
        );

        let full = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "id:22222222-2222-4222-8222-222222222222" }),
        );
        assert_eq!(full["isError"], false, "{full}");
        assert_eq!(
            full["structuredContent"]["text"],
            "Build pased\nKeep artifacts for audit"
        );
        assert_eq!(full["structuredContent"]["multiline"], true);
        let version = full["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let refused = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": "id:22222222-2222-4222-8222-222222222222",
                "version": version,
                "text": "Build passed",
            }),
        );
        assert_eq!(refused["isError"], true, "{refused}");
        assert_eq!(refused["structuredContent"]["error"]["code"], "multiline");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(on_disk.contains("Keep artifacts for audit"), "{on_disk}");

        let deleted = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": "id:22222222-2222-4222-8222-222222222222",
                "version": version,
            }),
        );
        assert_eq!(deleted["isError"], false, "{deleted}");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(!on_disk.contains("Build pased"), "{on_disk}");
    }

    #[test]
    fn standalone_note_can_be_inspected_edited_and_deleted_via_get_bullet() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Notes.md");
        std::fs::write(
            &file,
            "- Standalone top-level note\n  id:: 33333333-3333-4333-8333-333333333333\n- TODO Separate task\n  id:: 44444444-4444-4444-8444-444444444444\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let note = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "33333333-3333-4333-8333-333333333333" }),
        );
        assert_eq!(note["isError"], false, "{note}");
        assert_eq!(
            note["structuredContent"]["block_id"],
            "id:33333333-3333-4333-8333-333333333333"
        );
        assert_eq!(note["structuredContent"]["page"], "Notes");
        assert_eq!(
            note["structuredContent"]["text"],
            "Standalone top-level note"
        );
        assert_eq!(note["structuredContent"]["is_task"], false);
        assert_eq!(note["structuredContent"]["multiline"], false);
        let version = note["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let edited = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": "id:33333333-3333-4333-8333-333333333333",
                "version": version,
                "text": "Updated standalone note",
            }),
        );
        assert_eq!(edited["isError"], false, "{edited}");
        let next_version = edited["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let deleted = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": "id:33333333-3333-4333-8333-333333333333",
                "version": next_version,
            }),
        );
        assert_eq!(deleted["isError"], false, "{deleted}");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(!on_disk.contains("Updated standalone note"), "{on_disk}");

        let task_bullet = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "id:44444444-4444-4444-8444-444444444444" }),
        );
        assert_eq!(task_bullet["isError"], false, "{task_bullet}");
        assert_eq!(task_bullet["structuredContent"]["is_task"], true);
        assert!(task_bullet["structuredContent"].get("version").is_none());

        let missing = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "id:99999999-9999-4999-8999-999999999999" }),
        );
        assert_eq!(missing["isError"], true, "{missing}");
        assert_eq!(missing["structuredContent"]["error"]["code"], "not_found");
    }

    #[test]
    fn get_bullet_preserves_continuation_indentation_and_property_first_notes_stay_writable() {
        fn call(
            store: &mut TaskStore,
            tasks: &[Task],
            today: NaiveDate,
            name: &str,
            args: Value,
        ) -> Value {
            let out = execute(store, tasks, today, name, &args);
            serde_json::from_str(&out).unwrap()
        }

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Notes.md");
        std::fs::write(
            &file,
            "-\n  id:: 55555555-5555-4555-8555-555555555555\n      let x = 1;\n- id:: 66666666-6666-4666-8666-666666666666\n  TODO keep as note\n",
        )
        .unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let tasks = store.list(today, true).unwrap();

        let indented = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "id:55555555-5555-4555-8555-555555555555" }),
        );
        assert_eq!(indented["isError"], false, "{indented}");
        assert_eq!(indented["structuredContent"]["text"], "    let x = 1;");

        let prop_first = call(
            &mut store,
            &tasks,
            today,
            "get_bullet",
            json!({ "block_id": "id:66666666-6666-4666-8666-666666666666" }),
        );
        assert_eq!(prop_first["isError"], false, "{prop_first}");
        assert_eq!(prop_first["structuredContent"]["is_task"], false);
        let version = prop_first["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let edited = call(
            &mut store,
            &tasks,
            today,
            "edit_bullet",
            json!({
                "block_id": "id:66666666-6666-4666-8666-666666666666",
                "version": version,
                "text": "Rewritten property-first note",
            }),
        );
        assert_eq!(edited["isError"], false, "{edited}");
        let next_version = edited["structuredContent"]["version"]
            .as_str()
            .unwrap()
            .to_owned();

        let deleted = call(
            &mut store,
            &tasks,
            today,
            "delete_bullet",
            json!({
                "block_id": "id:66666666-6666-4666-8666-666666666666",
                "version": next_version,
            }),
        );
        assert_eq!(deleted["isError"], false, "{deleted}");
    }
}
