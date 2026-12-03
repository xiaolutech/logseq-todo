# MCP dev server

`mcp-dev` serves the same MCP tool surface as the app, without the GUI. It exists because the app
hosts the server in its own process: every tool change costs a GUI rebuild and a restart, and the
restart drops the client that was mid-conversation.

## Same everything

| | App | `mcp-dev` |
| --- | --- | --- |
| Settings | `Config::load()` | `Config::load()` — the same `config.json` |
| Port | `mcp.port`, else a free one | the same |
| Token | `mcp.token`, else minted per launch | the same |
| Endpoint file | written by `mcp::start` | written by `mcp::start` |
| Tools | `mcp::execute` | `mcp::execute` |

Because the endpoint file is shared, `logseq-todo --mcp-stdio` relays into whichever process wrote
it last — an MCP client configured against the app needs no change.

## Run it

```bash
cargo run --bin mcp-dev -- /path/to/graph
# or
LOGSEQ_GRAPH=/path/to/graph cargo run --bin mcp-dev
```

The graph falls back to the default graph in the settings. The server prints the address it bound
and then serves until the process is stopped.

## Quit the app first

One index, one graph, one writer. Every app process holds `mcp.lock` in the config directory shared
and `mcp-dev` holds it exclusively, each until the process ends, so neither starts while the other
runs: a second process would fight the first one's cache and its scans, and would republish the
endpoint under a client still connected to the first. `mcp-dev` also refuses when the configured
port is taken, or when the endpoint an older app left behind still answers. For the same reason it is not in a release bundle: `script/bundle-*` ships
`logseq-todo` only.

## What it does not cover

The GUI answers tool calls from its command queue and re-lists after a write; `mcp-dev` calls
`mcp::execute` directly against a store it owns and lists fresh before every call. The tool code is
identical, so a tool that works here works in the app; what the dev server does not exercise is the
queue itself and the app's post-write refresh.
