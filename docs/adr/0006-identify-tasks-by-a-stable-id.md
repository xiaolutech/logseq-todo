# ADR-0006: Identify tasks by a stable id

Status: Accepted
Date: 2026-12-01

## Context

The app reloads every task after each edit and after each external file change, so a task's `Vec` index does not survive a reload. Selection and the open editor were held as indexes and re-derived through a heuristic over durable ids, positions and text.

## Decision

The model computes a `TaskId` once, while parsing a block: the block's `id::` when it has one, otherwise a hash of page, position and text, the same value activity logs already used. `Task` carries it, the UI holds ids instead of `Vec` indexes, and lookups go through one `task_index`.

## Consequences

The remap heuristic and its paths are gone. A task without an `id::` property gets a new id when its text changes, so callers must re-resolve after a title edit. Existing activity logs keep matching.

## Amendment (2026-12-28): the no-UID path

No task or block is given an automatic `id::`; a graph where tasks state none is the default path,
not a degraded one (ADR-0016). Identity has two layers, both computed from a read and neither
written to Markdown:

- `Task::id()` (`src/tasks/task.rs`) is a hash of page, position and text. It backs activity keys
  and presentation hierarchy/previews (`src/presentation.rs`), survives a SQLite rebuild,
  distinguishes identical blocks by position, and changes when the block's own text or position
  changes; a caller re-resolves after an edit.
- `Task::reference_id()` is logseq-graph's projection-scoped `ephemeral:<uuid>` for the MCP surface
  (`src/mcp/tools.rs`). It is valid for the read that produced it and across writes that leave the
  block's own content aligned; it expires on a rewrite of that block, deletion, an ambiguous
  alignment (for example identical twins losing one) or an index rebuild, and a stale reference
  fails closed (`stale`/`not_found`/`anchor_missing`) instead of naming a neighbour. Its lifetime is
  logseq-graph ADR-0012/0019's, not this app's.

After the app's own in-place edit on an idless task, `TaskStore::refresh_reference` records the
old-to-new reference remap for the status write path, following chains to the current spelling
(`src/tasks/store.rs`). A title edit changes the block's own text and is not remapped: the caller
lists again.

Regression coverage of the full no-UID path — store edits, the MCP read/write/lease workflow,
external edits and index rebuilds, with byte-level assertions that no property enters Markdown —
lives in `src/tasks/task.rs`, `src/tasks/store/tests.rs`, `src/presentation.rs`, `src/mcp/tools.rs`
and `tests/no_uid_reliability.rs`.

The only write that assigns `id::` is the explicit jump-to-Logseq link in ADR-0003, taken on the
user's action; nothing on the automatic path calls it.
