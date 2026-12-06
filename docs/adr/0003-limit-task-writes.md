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

ADR-0012's tools may create a task on a page, on a journal day or under an existing task, and may
replace or delete a note bullet's text; that supersedes the creation sentence above. What may be put
on such a block is [ADR-0016](0016-no-property-of-its-own.md).

## Amendment (2026-12-06)

A planning stamp's repeater is now written here too: set, replaced or cleared on a field that
already has a date, with the day, time, time range and the other planning field left as written.
The decision above still holds where it matters — the app adds a schedule to an existing stamp, it
does not choose the date a task lives on.

A `/…` warning suffix is the one part of a stamp this edit will not rewrite. It states its own unit
and Logseq's own parser drops it, so a value that read the suffix as part of the rhythm would write
back a spelling that means something else. Replacing or clearing the whole token takes the suffix
with it; setting one is refused on a stamp that carries a suffix it cannot round-trip.
