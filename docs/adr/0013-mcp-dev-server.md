# ADR-0013: Serve MCP headlessly for development

Status: Accepted
Date: 2026-12-03

## Context

ADR-0012 puts the MCP server inside the GUI client. That is right for the product — one writer, one
index — but it makes every tool change cost a GUI rebuild and a restart, and a restart drops the
client that was mid-conversation. Developing the tool surface that way is slow enough that it gets
worked around instead of used.

## Decision

A second binary, `mcp-dev`, serves the same tool surface without the GUI. It reads the same
settings, binds the same port with the same token, and writes the same endpoint file, so
`logseq-todo --mcp-stdio` relays into whichever process wrote the endpoint last and no client
configuration changes. Requests are answered by `mcp::execute` directly against a store the process
owns, listing fresh before every call because nothing is watching the graph.

It and the app never run together: one index, one graph, one writer. App processes hold a lock
file shared and the dev server holds it exclusively, for the life of each process, so whichever
starts second refuses. It is not in a release bundle — `script/bundle-*` ships the app only — and
it sits behind the `mcp-dev` Cargo feature, so the wheel ADR-0014 publishes does not carry it
either.

## Consequences

A tool can be tried with one `cargo run --bin mcp-dev -- <graph>` instead of a rebuild and a
restart. What the dev server does not exercise is the GUI's command queue and its post-write
refresh, so the app stays the surface that matters before a release; both call `mcp::execute`, so a
tool that behaves here behaves there.

## Amendment (2026-12-03, settings from the command line)

`mcp-dev` also takes its MCP settings from the command line. `--mcp-enabled` and `--mcp-port <n>`
are laid over the settings file after it is read and are never written back, so a developer can
serve with MCP on without flipping `mcp.enabled` in the file the app shares. Precedence is command
line over file. `--help`/`-h` prints usage; an unknown option is an error rather than a graph path;
a port that is not a number is refused. The positional `<graph>` and `LOGSEQ_GRAPH` still work, in
either order with the flags.

The settings file is the app's, and an override that leaked into it would change the product for
someone who only meant to try a tool, so the dev server carries it for its own process and nothing
else. The app and the dev server still never serve together.
