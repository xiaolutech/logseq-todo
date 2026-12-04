//! Development entry point: serve the MCP tools for one graph without the GUI.
//!
//! Same settings, same port, same token and the same endpoint file as the app, so an MCP client
//! configured against `logseq-todo --mcp-stdio` reaches this process unchanged. Not shipped.

use std::path::PathBuf;

use logseq_todo::config::Config;

fn main() {
    let config = Config::load();
    let options = match logseq_todo::mcp::parse_dev_args(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err(error) if error.to_string() == logseq_todo::mcp::DEV_USAGE => {
            println!("{}", logseq_todo::mcp::DEV_USAGE);
            return;
        }
        Err(error) => {
            eprintln!("mcp-dev: {error:#}");
            std::process::exit(2);
        }
    };
    let graph = options
        .graph
        .or_else(|| std::env::var_os("LOGSEQ_GRAPH").map(PathBuf::from))
        .or_else(|| config.default_graph.clone().filter(|path| path.is_dir()));
    let Some(graph) = graph else {
        eprintln!(
            "{}\nSet LOGSEQ_GRAPH or a default graph in the app settings instead.",
            logseq_todo::mcp::DEV_USAGE
        );
        std::process::exit(2);
    };
    let mut settings = config.mcp;
    options.mcp.apply_to(&mut settings);
    if let Err(error) = logseq_todo::mcp::run_headless(&graph, &settings) {
        eprintln!("mcp-dev: {error:#}");
        std::process::exit(1);
    }
}
