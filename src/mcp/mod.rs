//! MCP 2026-07-28 support: protocol framing, tools and the GUI-hosted transport.
//!
//! Each concern lives in its own module. The app only sees the facade: parse a request, enqueue it
//! as a command, and answer through the reply channel.

mod protocol;
mod tools;
mod transport;

pub use protocol::{
    Envelope, Request, RequestKind, direct_response, failure, graph_changed, no_graph, parse,
    success,
};
pub use tools::execute;
pub use transport::{Server, bridge, endpoint_path, start};
