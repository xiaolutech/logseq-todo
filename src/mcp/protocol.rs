//! MCP 2026-07-28 JSON-RPC framing and the advertised tool surface.

use anyhow::{Context as _, Result, anyhow, ensure};
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: &str = "2026-07-28";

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
        RequestKind::Discover => json!({
            "supportedVersions": [PROTOCOL_VERSION],
            "capabilities": { "tools": {} },
            "_meta": { "io.modelcontextprotocol/serverInfo": { "name": "logseq-todo", "version": env!("CARGO_PKG_VERSION") } },
        }),
        RequestKind::ListTools => tool_definitions(),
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
                    "text": { "type": "string", "description": "One line of progress." },
                    "op_id": { "type": "string", "description": "Optional idempotency key." }
                }, "required": ["task_id", "text"] },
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

    #[test]
    fn direct_results_carry_the_protocol_result_type() {
        let request = Request {
            id: json!(1),
            kind: RequestKind::ListTools,
        };
        let response: Value = serde_json::from_str(&direct_response(&request)).unwrap();
        assert_eq!(response["result"]["resultType"], "complete");
        assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 6);
    }
}
