//! MCP 2026-07-28 support: protocol framing, tools and the GUI-hosted transport.
//!
//! Each concern lives in its own module. The app only sees the facade: parse a request, enqueue it
//! as a command, and answer through the reply channel.

mod dev;
mod protocol;
mod standalone;
mod tools;
mod transport;

pub use dev::{
    Options as DevOptions, USAGE as DEV_USAGE, parse_args as parse_dev_args, run as run_headless,
};
pub use protocol::{
    Envelope, Request, RequestKind, direct_response, failure, graph_changed, no_graph, parse,
    success,
};
pub use standalone::run as run_stdio;
pub use tools::{execute, execute_result};
pub use transport::{Server, bridge, claim, endpoint_path, start};
