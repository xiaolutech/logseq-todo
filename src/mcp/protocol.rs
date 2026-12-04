//! MCP 2026-07-28 JSON-RPC framing and the advertised tool surface.

use anyhow::{Context as _, Result, anyhow, ensure};
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: &str = "2026-07-28";

/// The discovery and tool lists only change with the binary, so clients may cache them.
const LIST_TTL_MS: u64 = 3_600_000;

#[derive(Debug, Clone)]
pub enum RequestKind {
    Discover,
    ListTools,
    Call { name: String, arguments: Value },
}

#[derive(Debug, Clone)]
pub struct Request {
    pub id: Value,
    pub kind: RequestKind,
}

pub struct Envelope {
    pub request: Request,
    pub reply: async_channel::Sender<String>,
}

pub fn parse(value: &Value) -> Result<Request> {
    ensure!(
        value.get("jsonrpc") == Some(&json!("2.0")),
        "not JSON-RPC 2.0"
    );
    let id = value.get("id").cloned().context("missing request id")?;
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .context("missing method")?;
    let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
    let kind = match method {
        "server/discover" => RequestKind::Discover,
        "tools/list" => RequestKind::ListTools,
        "tools/call" => RequestKind::Call {
            name: params
                .get("name")
                .and_then(Value::as_str)
                .context("missing tool name")?
                .to_owned(),
            arguments: params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({})),
        },
        other => return Err(anyhow!("unknown method: {other}")),
    };
    Ok(Request { id, kind })
}

fn cacheable(mut result: Value) -> Value {
    result["ttlMs"] = json!(LIST_TTL_MS);
    result["cacheScope"] = json!("public");
    result
}

fn with_result_type(mut result: Value) -> Value {
    result["resultType"] = json!("complete");
    result
}

pub fn success(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": with_result_type(result) })
}

pub fn failure(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

pub fn direct_response(request: &Request) -> String {
    let result = match &request.kind {
        RequestKind::Discover => cacheable(json!({
            "supportedVersions": [PROTOCOL_VERSION],
            "capabilities": { "tools": {} },
            "_meta": { "io.modelcontextprotocol/serverInfo": { "name": "logseq-todo", "version": crate::VERSION } },
        })),
        RequestKind::ListTools => cacheable(tool_definitions()),
        RequestKind::Call { .. } => json!({}),
    };
    serde_json::to_string(&success(&request.id, result)).unwrap_or_default()
}

pub fn graph_changed(id: &Value) -> String {
    serde_json::to_string(&failure(
        id,
        -32002,
        "The open graph changed. Retry the request.",
    ))
    .unwrap_or_default()
}

pub fn no_graph(id: &Value) -> String {
    serde_json::to_string(&failure(id, -32001, "No graph is open yet.")).unwrap_or_default()
}

fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "list_current_tasks",
                "description": "Tasks needing attention now: today, overdue and work in progress.",
                "inputSchema": { "type": "object", "properties": {
                    "keywords": { "type": "array", "items": { "type": "string" }, "description": "Optional title/page filters, ANDed." }
                } },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "list_page_tasks",
                "description": "Tasks on one Logseq page, or on a journal day.",
                "inputSchema": { "type": "object", "properties": {
                    "page": { "type": "string", "description": "Page name or ISO journal date." },
                    "include_done": { "type": "boolean", "default": false }
                }, "required": ["page"] },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "search_tasks",
                "description": "Find tasks by keywords in title, page, tags or child bullets.",
                "inputSchema": { "type": "object", "properties": {
                    "keywords": { "type": "array", "items": { "type": "string" } },
                    "include_done": { "type": "boolean", "default": false }
                }, "required": ["keywords"] },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "search_pages",
                "description": "Find Logseq pages by name; optionally sample their backlinks.",
                "inputSchema": { "type": "object", "properties": {
                    "keywords": { "type": "array", "items": { "type": "string" } },
                    "limit": { "type": "integer", "default": 20 },
                    "include_backlinks": { "type": "boolean", "default": false }
                }, "required": ["keywords"] },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "get_task_context",
                "description": "One task with its ancestry, outline and tags; links are opt-in.",
                "inputSchema": { "type": "object", "properties": {
                    "task_id": { "type": "string" },
                    "include_references": { "type": "boolean", "default": false },
                    "include_backlinks": { "type": "boolean", "default": false },
                    "include_siblings": { "type": "boolean", "default": false }
                }, "required": ["task_id"] },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "append_progress",
                "description": "Append one stage-completion bullet under an existing task.",
                "inputSchema": { "type": "object", "properties": {
                    "task_id": { "type": "string" },
                    "text": { "type": "string", "description": "One line of progress." }
                }, "required": ["task_id", "text"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false }
            },
            {
                "name": "get_bullet",
                "description": "Read one bullet by its durable id: its page, full text and, for a note, the version token edit_bullet and delete_bullet need.",
                "inputSchema": { "type": "object", "properties": {
                    "block_id": { "type": "string", "description": "The id: a bullet states, with or without the id: prefix." }
                }, "required": ["block_id"] },
                "annotations": { "readOnlyHint": true, "destructiveHint": false }
            },
            {
                "name": "edit_bullet",
                "description": "Replace the text of an existing single-line bullet, keeping its properties and children. Task bullets and multiline notes are refused.",
                "inputSchema": { "type": "object", "properties": {
                    "block_id": { "type": "string", "description": "The id: a bullet was created or returned with." },
                    "version": { "type": "string", "description": "The version token returned by get_bullet, get_task_context, append_progress, or a previous edit_bullet." },
                    "text": { "type": "string", "description": "New text, one line." }
                }, "required": ["block_id", "version", "text"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false }
            },
            {
                "name": "delete_bullet",
                "description": "Delete a bullet; its children move up into its place. Task bullets are refused; use the task tools for them.",
                "inputSchema": { "type": "object", "properties": {
                    "block_id": { "type": "string", "description": "The id: a bullet was created or returned with." },
                    "version": { "type": "string", "description": "The version token returned by get_bullet, get_task_context, append_progress, or a previous edit_bullet." }
                }, "required": ["block_id", "version"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false }
            },
            {
                "name": "start_task",
                "description": "Start a task that is still TODO: it becomes DOING. The call names the status it read, so of two callers that read the same task only the first one writes.",
                "inputSchema": { "type": "object", "properties": {
                    "task_id": { "type": "string" },
                    "expected_status": { "type": "string", "description": "The status the caller last read, as a Logseq marker and case-insensitive (TODO, DOING, …). The write happens only while the task still carries it." }
                }, "required": ["task_id", "expected_status"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
            },
            {
                "name": "create_task",
                "description": "Create one task on a page, on a journal day, or under an existing task.",
                "inputSchema": { "type": "object", "properties": {
                    "title": { "type": "string", "description": "One line, without a task marker." },
                    "page": { "type": "string", "description": "Page name, or an ISO journal date such as 2026-12-03." },
                    "parent_task_id": { "type": "string", "description": "Nest under this task instead of naming a page." },
                    "status": { "type": "string", "description": "TODO (default), DOING, LATER, NOW or WAITING." }
                }, "required": ["title"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false }
            },
            {
                "name": "complete_task",
                "description": "Mark a task DONE, when it still carries the status the caller read. A task already done, and a canceled task, are left as they are.",
                "inputSchema": { "type": "object", "properties": {
                    "task_id": { "type": "string" },
                    "expected_status": { "type": "string", "description": "The status the caller last read, as a Logseq marker and case-insensitive (DOING, TODO, …). The write happens only while the task still carries it." }
                }, "required": ["task_id", "expected_status"] },
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true }
            }
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_the_three_methods_and_rejects_others() {
        let discover =
            parse(&json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}})).unwrap();
        assert!(matches!(discover.kind, RequestKind::Discover));
        let call = parse(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"x","arguments":{}}})).unwrap();
        assert!(matches!(call.kind, RequestKind::Call { .. }));
        assert!(parse(&json!({"jsonrpc":"2.0","id":3,"method":"nope"})).is_err());
    }

    fn direct_result(kind: RequestKind) -> Value {
        let request = Request { id: json!(1), kind };
        let response: Value = serde_json::from_str(&direct_response(&request)).unwrap();
        response["result"].clone()
    }

    #[test]
    fn direct_results_carry_the_protocol_result_type() {
        let result = direct_result(RequestKind::ListTools);
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["tools"].as_array().unwrap().len(), 12);
    }

    #[test]
    fn a_status_write_names_the_status_it_read_and_pause_is_gone() {
        let tools = direct_result(RequestKind::ListTools);
        let tools = tools["tools"].as_array().unwrap();

        // Putting a task back is the user's call: the surface has no tool that undoes a start.
        assert!(
            tools.iter().all(|tool| tool["name"] != "pause_task"),
            "pause_task must not be advertised any more"
        );
        for name in ["start_task", "complete_task"] {
            let tool = tools
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap_or_else(|| panic!("{name} is advertised"));
            assert!(
                tool["inputSchema"]["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("expected_status")),
                "{name} has to name the status it read"
            );
        }
    }

    #[test]
    fn discovery_and_tool_lists_carry_required_cache_hints() {
        for result in [
            direct_result(RequestKind::Discover),
            direct_result(RequestKind::ListTools),
        ] {
            assert!(result["ttlMs"].as_u64().is_some());
            assert_eq!(result["cacheScope"], "public");
        }
    }

    #[test]
    fn the_writes_take_no_idempotency_key() {
        let tools = direct_result(RequestKind::ListTools);
        for name in ["append_progress", "create_task"] {
            let tool = tools["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap();
            assert!(
                !tool["inputSchema"]["properties"]
                    .as_object()
                    .unwrap()
                    .contains_key("op_id"),
                "{name} must not take an op_id"
            );
        }
        for name in ["append_progress", "create_task"] {
            let tool = tools["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap();
            assert_eq!(tool["annotations"]["idempotentHint"], false, "{name}");
        }
    }
}
