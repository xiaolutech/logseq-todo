# ADR-0016: Write no property of the app's own

Status: Accepted
Date: 2026-12-04

## Context

An MCP write could leave `source:: agent` provenance, an `op::` retry key or an `id::` on the block
it created. Each is the app's bookkeeping, and each would sit in the user's file.

## Decision

A block the app writes is the caller's text and nothing else. A reference comes from a read and
expires when the page moves, so a caller that repeats a write reads first.

## Consequences

A retried call is not idempotent: a second append writes a second note, a second `create_task` a
second task.

## Amendment (2026-12-28): no-UID regression coverage

The no-UID path is the default and must remain safe: ordinary edits, child appends, task creation
and status writes operate on blocks that state no `id::` and leave Markdown as the caller's text
plus Logseq's own fields (status marker, priority, planning stamp, and `collapsed::` where folding
is explicitly written). No path writes `id::`, `source::`, `op::` or another app property
automatically; only the explicit jump-to-Logseq source link in ADR-0003 may assign `id::` on the
user's action.

The behavioral contract and its two identity layers are in ADR-0006's no-UID amendment; regression
tests assert the absence of app properties in the written bytes, the retry non-idempotence of
appends and creates, and the create-to-view/calendar chain in `src/tasks/store/tests.rs`,
`src/mcp/tools.rs` and `tests/no_uid_reliability.rs`.
