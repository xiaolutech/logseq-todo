# ADR-0014: Serve MCP over stdio without the app

Status: Accepted
Date: 2026-12-04

## Context

ADR-0012 puts the MCP server in the GUI process and lists "a server that runs when the app is
closed" as a non-goal. That keeps one writer and one index, but makes the app a dependency of every
MCP client: a client answers only while the app runs, and the endpoint file it follows outlives the
process that wrote it. A leftover process holding the port invents the answers — a dev server left
behind once served every call from an empty fixture graph while the real graph was never read. An
MCP client also has no window to show, and starting one to read a task list is the wrong price.

## Decision

`logseq-todo --mcp-serve [--graph PATH]` serves the tool surface on stdio from a store the process
opens itself. It opens no socket and writes no endpoint file, so nothing can follow it into the next
run. Requests are answered by the same `mcp::execute` the app and the dev server use, listing fresh
before every call because nothing watches the graph.

Two rules keep the single writer that ADR-0012 wanted:

- A named graph (`--graph`, `LOGSEQ_GRAPH`) is served locally, because the caller chose it and
  relaying would answer for another graph. If the app is also serving, stderr says so; the graph
  write lock still serialises writes.
- Without a named graph, a serving app answers instead: the process relays and never becomes a
  second writer.

Published on PyPI as `logseq-todo`, so `uvx logseq-todo --mcp-serve` runs it with no Rust toolchain.
The wheel carries the executable rather than a launcher that downloads one, so nothing is unpacked
at run time; packaging details live in `pyproject.toml` and `packaging/`.

`mcp-dev` is the same surface for development: same store, same `mcp::execute`, behind the `mcp-dev`
Cargo feature and in no shipped artifact. It and the app never run together — each holds the graph
lock, so whichever starts second refuses — and its flags are `docs/mcp-dev.md`'s.

## Consequences

An MCP client starts one command and reads the graph with no app running, which amends the
ADR-0012 non-goal. What it gives up: the app's command queue and post-write refresh, so a write made
here reaches the app only through the file watcher. Two processes opening the same graph are now
ordinary rather than refused, so the graph lock, not the architecture, is what serialises them.

The wheel is built per platform, and a platform without one falls back to the source distribution,
which compiles and needs a Rust toolchain — the cost of shipping a real binary instead of a
launcher.
