//! The MCP tool surface served over stdio by a process that owns the graph.
//!
//! The app hosts the server in its own process (ADR-0012), so an MCP client can only reach it while
//! the GUI runs. This module removes that condition: `logseq-todo --mcp-serve` answers the same
//! tools from a store it opens itself, which is what lets a client start one command and get the
//! graph with no window, no socket and no endpoint file to follow. ADR-0014 records the amendment.
//!
//! When an app is already serving, the same command relays into it instead of opening a second
//! writer, so one command works in both states.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

use anyhow::{Context as _, Result};
use serde_json::Value;

use super::{dev, protocol, transport};
use crate::tasks::TaskStore;

/// Bytes one request line may occupy before it is refused as malformed.
const FRAME: u64 = 1 << 20;
/// The startup line: the graph this process serves and the build serving it.
///
/// The MCP server a client reaches is a process started from somewhere else — a released wheel, a
/// working tree, a wrapper script. Naming the build here is what lets the client tell which one it
/// got, instead of discovering it from the writes that build made.
fn banner(graph: &Path, build_sha: Option<&str>) -> String {
    let version = crate::VERSION;
    match build_sha.map(str::trim).filter(|sha| !sha.is_empty()) {
        Some(sha) => {
            format!(
                "Logseq Todo MCP on stdio for {} (v{version}+{sha})",
                graph.display()
            )
        }
        None => format!(
            "Logseq Todo MCP on stdio for {} (v{version})",
            graph.display()
        ),
    }
}

/// Serve `graph` from this process, relaying to a running app when no graph was named.
///
/// A named graph means the caller chose one, so relaying would answer for a graph other than the
/// one on the command line. Without one, the app is the better answer: it already serves its own
/// graph and stays the single writer.
pub fn run(graph: &Path, prefer_app: bool) -> Result<()> {
    let app = serving_app_address();
    if let Some(address) = app.filter(|_| prefer_app) {
        eprintln!("Logseq Todo is serving MCP at {address}; relaying to it");
        transport::bridge();
        return Ok(());
    }
    if let Some(address) = app {
        eprintln!(
            "warning: Logseq Todo is also serving at {address}; writes are serialised by the graph lock"
        );
    }
    let store =
        TaskStore::open(graph).with_context(|| format!("Cannot open {}", graph.display()))?;
    let build_sha = std::env::var("LOGSEQ_TODO_BUILD_SHA").ok();
    eprintln!("{}", banner(graph, build_sha.as_deref()));
    serve(store, std::io::stdin().lock(), std::io::stdout().lock())
}

/// Answer requests from `input` until it ends, one JSON-RPC line per request.
///
/// Every list is taken fresh: nothing watches the graph here, so a tool call that reused a cached
/// list would answer with what Logseq wrote before the last call.
pub fn serve(mut store: TaskStore, input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut reader = BufReader::new(input);
    while let Some(line) = read_frame(&mut reader)? {
        if line.trim().is_empty() {
            continue;
        }
        let Some(response) = respond(&mut store, line.trim()) else {
            continue;
        };
        writeln!(output, "{response}")?;
        output.flush()?;
    }
    Ok(())
}

/// One newline-terminated frame of at most [`FRAME`] bytes; `None` on end of input.
fn read_frame(reader: &mut impl BufRead) -> Result<Option<String>> {
    let mut line = String::new();
    if reader.take(FRAME).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    anyhow::ensure!(
        line.ends_with('\n'),
        "a request line ran past {FRAME} bytes or ended without a newline"
    );
    Ok(Some(line))
}

/// The answer to one line, or `None` for a notification, which takes no answer.
fn respond(store: &mut TaskStore, line: &str) -> Option<String> {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return Some(
                protocol::failure(&Value::Null, -32700, &format!("parse error: {error}"))
                    .to_string(),
            );
        }
    };
    value.get("id")?;
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    Some(match protocol::parse(&value) {
        Ok(request) => dev::answer(store, &request),
        Err(error) => protocol::failure(&id, -32600, &error.to_string()).to_string(),
    })
}

/// The address of an app that still answers, if one is running.
///
/// The endpoint file outlives the app, so answering is the test, not existing. A connection also
/// fails fast when nothing listens, which is what makes this cheap enough to do at startup.
fn serving_app_address() -> Option<SocketAddr> {
    let text = std::fs::read_to_string(transport::endpoint_path()?).ok()?;
    let address: SocketAddr = text.lines().next()?.parse().ok()?;
    TcpStream::connect_timeout(&address, Duration::from_millis(200))
        .ok()
        .map(|_| address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A graph with one page, and a store whose index stays inside the temporary directory.
    fn studio(tmp: &tempfile::TempDir) -> (TaskStore, std::path::PathBuf) {
        let root = tmp.path().join("graph");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        let file = root.join("pages/Studio.md");
        std::fs::write(&file, "- TODO Existing\n").unwrap();
        let store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        (store, file)
    }

    fn session(store: TaskStore, requests: &[Value]) -> Vec<Value> {
        let input: String = requests
            .iter()
            .map(|request| format!("{request}\n"))
            .collect();
        let mut output = Vec::new();
        serve(store, input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn a_session_lists_and_writes_without_a_gui() {
        let tmp = tempfile::tempdir().unwrap();
        let (store, file) = studio(&tmp);

        let answers = session(
            store,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover" }),
                json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                        "params": { "name": "list_page_tasks", "arguments": { "page": "Studio" } } }),
                json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                        "params": { "name": "create_task",
                                    "arguments": { "title": "Headless", "page": "Studio" } } }),
                json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                        "params": { "name": "list_page_tasks", "arguments": { "page": "Studio" } } }),
            ],
        );

        assert_eq!(answers.len(), 4, "{answers:?}");
        assert_eq!(
            answers[0]["result"]["supportedVersions"][0],
            protocol::PROTOCOL_VERSION
        );
        assert_eq!(
            answers[1]["result"]["structuredContent"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(answers[2]["result"]["isError"], false);
        assert_eq!(
            answers[3]["result"]["structuredContent"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("TODO Headless"),
            "the write reached the page"
        );
    }

    #[test]
    fn a_notification_gets_no_answer_and_a_bad_line_gets_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let (store, _) = studio(&tmp);

        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "not json\n",
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"name\":\"nope\"}}\n",
        );
        let mut output = Vec::new();
        serve(store, input.as_bytes(), &mut output).unwrap();
        let lines: Vec<&str> = std::str::from_utf8(&output).unwrap().lines().collect();

        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(
            serde_json::from_str::<Value>(lines[0]).unwrap()["error"]["code"],
            -32700
        );
        let unknown = serde_json::from_str::<Value>(lines[1]).unwrap();
        assert_eq!(unknown["result"]["isError"], true);
        assert_eq!(
            unknown["result"]["structuredContent"]["error"]["code"],
            "unknown_tool"
        );
    }
    #[test]
    fn banner_names_the_build() {
        let graph = Path::new("/tmp/graph");

        assert_eq!(
            banner(graph, None),
            format!(
                "Logseq Todo MCP on stdio for /tmp/graph (v{})",
                crate::VERSION
            )
        );
        assert_eq!(
            banner(graph, Some("4a8e948")),
            format!(
                "Logseq Todo MCP on stdio for /tmp/graph (v{}+4a8e948)",
                crate::VERSION
            )
        );
        assert_eq!(
            banner(graph, Some("  ")),
            format!(
                "Logseq Todo MCP on stdio for /tmp/graph (v{})",
                crate::VERSION
            )
        );
    }
}
