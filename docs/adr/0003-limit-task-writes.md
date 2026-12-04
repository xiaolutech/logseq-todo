# ADR-0003: Limit writes to existing tasks

Status: Accepted
Date: 2026-12-01

## Context

The companion app needs quick edits without owning task placement or rewriting Markdown behind another editor's back.

## Decision

Use logseq-graph's conflict-checked task write API for completion, status, priority, and planning date changes, and its versioned page commit API for text changes. Task and subtask creation remain in Logseq.

An explicit jump to Logseq may assign a UUID to the existing task block using logseq-graph's conflict-checked property API. Existing IDs are not rewritten. If the block cannot be linked directly, open its page instead.

Single-task pages may persist folds on existing task and note blocks; list disclosure stays local ([ADR-0011](0011-separate-list-disclosure-from-graph-folding.md)).

## Consequences

Scheduled and deadline fields can be cleared independently. Changing a date preserves the existing time range and repeater. Conflicting writes are reported instead of silently overwriting external changes.

## Amendment (2026-12-03)

ADR-0012 permits the embedded MCP server to append one child bullet under an existing task, to
create a new task on a page, on a journal day or under an existing task, and to start, pause or
complete a task. Both writes are conflict-checked and add no property of their own — neither writes
an `id::`, so a block an agent created or extended is the caller's text and nothing else; the status
one goes through the same `Change::Status` path the keyboard shortcut uses. Text replacement and
arbitrary property writes remain outside the app; the sentence above reserving task and subtask
creation to Logseq is superseded for this one MCP tool.

Text replacement is now permitted for a non-task bullet, through `edit_bullet` and `delete_bullet`
(ADR-0012's note-bullet amendment). A task's own text still stays outside the app.
