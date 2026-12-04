# ADR-0014: Serve MCP over stdio without the app

Status: Accepted
Date: 2026-12-04

## Context

ADR-0012 puts the MCP server in the GUI process, and lists "a server that runs when the app is
closed" as a non-goal. That keeps one writer and one index, but it makes the app a dependency of
every MCP client: a client configured against `--mcp-stdio` answers only while the app runs, and the
endpoint file it follows outlives the app that wrote it. A stale endpoint is not merely useless — a
process that still holds the port invents the answers, and a development server left behind did
exactly that: every tool call succeeded against an empty fixture graph while the real graph was
never read.

An MCP client also has no window to show. Making it start one, and keep it running, is the wrong
price for reading a task list.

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

`packaging/npm` publishes this as `npx logseq-todo-mcp`. The package carries no binary: it downloads
the release for its own version, takes the executable out of the app bundle and caches it, so the
published artifact is the build the app ships rather than a second one to keep in step.

## Consequences

An MCP client starts one command and reads the graph with no app running, which amends the
ADR-0012 non-goal. What it gives up: the app's command queue and post-write refresh, so a write made
here reaches the app only through the file watcher. Two processes opening the same graph are now
ordinary rather than refused, so the graph lock, not the architecture, is what serialises them.

Only Apple silicon macOS is published as an archive. Windows ships an installer and Linux builds do
not ship, so those need the app installed and `LOGSEQ_TODO_BIN` pointing at its executable.
