# ADR-0006: Identify tasks by a stable id

Status: Accepted
Date: 2026-12-01

## Context

The app reloads every task after each edit and after each external file change, so a task's `Vec` index does not survive a reload. Selection and the open editor were held as indexes and re-derived through a heuristic over durable ids, positions and text.

## Decision

The model computes a `TaskId` once, while parsing a block: the block's `id::` when it has one, otherwise a hash of page, position and text, the same value activity logs already used. `Task` carries it, the UI holds ids instead of `Vec` indexes, and lookups go through one `task_index`.

## Consequences

The remap heuristic and its paths are gone. A task without an `id::` property gets a new id when its text changes, so callers must re-resolve after a title edit. Existing activity logs keep matching.
