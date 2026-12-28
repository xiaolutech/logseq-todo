/// The crate version: the one string the app UI and the MCP server both report.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod config;
pub mod mcp;
pub mod paths;
pub mod presentation;
pub mod sidecar;
pub mod tasks;
pub mod telemetry;
