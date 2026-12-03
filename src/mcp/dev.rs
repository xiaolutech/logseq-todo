//! Headless MCP server for developing the tools without rebuilding the GUI.
//!
//! The app hosts the server in its own process, which means every tool change costs a GUI rebuild
//! and a restart — and a restart drops the client that was mid-conversation. This module serves the
//! same tools over the same loopback socket, from the same settings and with the same endpoint
//! file, so `logseq-todo --mcp-stdio` relays into whichever process wrote the endpoint last.
//!
//! It is a development entry point, not a second product: the release bundles only the app, and it
//! refuses to start beside the app because two processes would share one index and one graph.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use chrono::Local;

use super::tools::tool_error;
use crate::config::Config;
use crate::mcp::{self, Request, RequestKind};
use crate::tasks::TaskStore;

/// Answer one request against a store this process owns.
///
/// The list is taken fresh for every call: the GUI keeps it in memory and refreshes on a watcher,
/// while a headless process has nothing watching, so `Freshness::CheckNow` is the only way a tool
/// sees what Logseq wrote since the last call.
pub fn answer(store: &mut TaskStore, request: &Request) -> String {
    match &request.kind {
        RequestKind::Call { name, arguments } => {
            let today = Local::now().date_naive();
            let result = match store.list(today, true) {
                Ok(tasks) => {
                    serde_json::from_str(&mcp::execute(store, &tasks, today, name, arguments))
                        .unwrap_or_default()
                }
                // An empty list would read as a graph with no tasks.
                Err(error) => tool_error("graph", format!("{error:#}")),
            };
            serde_json::to_string(&mcp::success(&request.id, result)).unwrap_or_default()
        }
        _ => mcp::direct_response(request),
    }
}

/// Serve the MCP tools for one graph until the process is stopped.
pub fn run(graph: &Path) -> Result<()> {
    let config = Config::load();
    ensure!(
        config.mcp.enabled,
        "MCP is switched off in the settings; switch it on in the app first"
    );
    // One index, one writer: a second process would fight the app's cache and its scans. The claim
    // is held until the process ends, and the app refuses to start while it is.
    let Some(_claim) = mcp::claim(true)? else {
        anyhow::bail!(
            "Logseq Todo or another dev server is running — quit it before starting the dev server"
        );
    };
    refuse_when_the_app_is_running(&config)?;
    let mut store =
        TaskStore::open(graph).with_context(|| format!("Cannot open {}", graph.display()))?;
    let (queue, incoming) = async_channel::unbounded::<mcp::Envelope>();
    std::thread::Builder::new()
        .name("mcp-dev-tools".to_owned())
        .spawn(move || {
            while let Ok(envelope) = incoming.recv_blocking() {
                let response = answer(&mut store, &envelope.request);
                let _ = envelope.reply.try_send(response);
            }
        })
        .context("Cannot start the tool thread")?;
    let Some(server) = mcp::start(queue, &config.mcp)? else {
        anyhow::bail!("MCP is switched off in the settings");
    };
    eprintln!(
        "MCP dev server on {} for {}",
        server.address(),
        graph.display()
    );
    loop {
        std::thread::park();
    }
}

/// Refuse to run beside an app that predates the claim: the configured port, and the endpoint the
/// app left behind.
fn refuse_when_the_app_is_running(config: &Config) -> Result<()> {
    if let Some(port) = config.mcp.port.filter(|port| *port != 0) {
        let free = std::net::TcpListener::bind(("127.0.0.1", port)).is_ok();
        ensure!(
            free,
            "Port {port} is already in use — quit Logseq Todo before starting the dev server"
        );
    }
    if let Some(address) = mcp::endpoint_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.lines().next().and_then(|line| line.parse().ok()))
        .filter(|address: &std::net::SocketAddr| {
            std::net::TcpStream::connect_timeout(address, Duration::from_millis(200)).is_ok()
        })
    {
        anyhow::bail!(
            "Logseq Todo is already serving MCP at {address} — quit it before starting the dev server"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{Request, RequestKind};
    use serde_json::{Value, json};

    fn call(store: &mut TaskStore, name: &str, arguments: Value) -> Value {
        let request = Request {
            id: json!(1),
            kind: RequestKind::Call {
                name: name.to_owned(),
                arguments,
            },
        };
        let response: Value = serde_json::from_str(&answer(store, &request)).unwrap();
        response["result"].clone()
    }

    #[test]
    fn a_headless_call_reaches_the_graph() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(&file, "- TODO Existing\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();

        let created = call(
            &mut store,
            "create_task",
            json!({ "title": "Headless", "page": "Studio", "op_id": "headless" }),
        );

        assert_eq!(created["isError"], false, "{created}");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Headless")
        );
    }

    #[test]
    fn a_graph_that_cannot_be_read_is_an_error_not_an_empty_list() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(root.join("pages/Studio.md"), "- TODO Existing\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        let listed = call(&mut store, "list_page_tasks", json!({ "page": "Studio" }));

        assert_eq!(listed["isError"], true, "{listed}");
        assert_eq!(listed["structuredContent"]["error"]["code"], "graph");
    }

    #[test]
    fn discovery_and_tool_lists_answer_without_a_store() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();

        let request = Request {
            id: json!(2),
            kind: RequestKind::ListTools,
        };
        let response: Value = serde_json::from_str(&answer(&mut store, &request)).unwrap();

        assert_eq!(response["result"]["resultType"], "complete");
        let tools = response["result"]["tools"].as_array().unwrap();
        assert!(
            tools.iter().any(|tool| tool["name"] == "append_progress"),
            "the tool surface is the app's own: {tools:?}"
        );
    }
}
