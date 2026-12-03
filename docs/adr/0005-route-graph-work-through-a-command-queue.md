# ADR-0005: Route graph work through a command queue

Status: Accepted
Date: 2026-12-01

## Context

Every graph operation used to be one of three copy-pasted spawn blocks gated by a single busy flag. An action issued while a refresh was running was dropped silently, and the file watcher polled that flag every 200 ms for a moment it could reload in.

## Decision

Every graph read and write is a `Command` on one queue drained by one worker, one command at a time against the store. Queued work merges only when it is provably equivalent: a refresh folds into the pending refresh with `full` sticky and paths unioned, an edit keeps FIFO order and resolves its task by id when it runs, and opening a graph discards work for the previous one. `busy` is derived from the queue, and every completion path pumps the next command.

## Consequences

Actions queue instead of vanishing, and the watcher merges events into the pending refresh instead of polling. Graph work is serialised, so a slow write delays the reads behind it, and a command can become a no-op when its task no longer exists.

## Amendment (2026-12-03)

`Command::Mcp` carries an MCP tool call and a reply channel. It follows the `Edit` FIFO rule and is never coalesced. An `Open` replies with a "graph changed" error instead of dropping a pending request, so a caller can never wait forever.
