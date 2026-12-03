//! Development entry point: serve the MCP tools for one graph without the GUI.
//!
//! Same settings, same port, same token and the same endpoint file as the app, so an MCP client
//! configured against `logseq-todo --mcp-stdio` reaches this process unchanged. Not shipped.

use std::path::PathBuf;

use logseq_todo::config::Config;

fn main() {
    let config = Config::load();
    let graph = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOGSEQ_GRAPH").map(PathBuf::from))
        .or_else(|| config.default_graph.clone().filter(|path| path.is_dir()));
    let Some(graph) = graph else {
        eprintln!(
            "Usage: mcp-dev <graph>\nSet LOGSEQ_GRAPH or a default graph in the app settings instead."
        );
        std::process::exit(2);
    };
    if let Err(error) = logseq_todo::mcp::run_headless(&graph) {
        eprintln!("mcp-dev: {error:#}");
        std::process::exit(1);
    }
}
