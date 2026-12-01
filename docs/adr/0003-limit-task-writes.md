# ADR-0003: Limit writes to existing task status and content

Status: Accepted
Date: 2026-12-01

## Context

The companion app needs quick edits without owning task placement or rewriting Markdown behind another editor's back.

## Decision

Use logseq-graph's conflict-checked task write API for completion and status changes, and its versioned page commit API for text changes. Only status and task text are editable; task and subtask creation and priority and date edits remain in Logseq.

## Consequences

The app can show priority and dates without offering controls that change them. Conflicting writes are reported instead of silently overwriting external changes.
