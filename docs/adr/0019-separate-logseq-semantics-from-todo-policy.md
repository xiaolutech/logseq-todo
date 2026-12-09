# ADR-0019: Separate Logseq semantics from Todo policy

Status: Accepted
Date: 2026-12-09

## Context

A Logseq-compatible app must agree with other clients on what the graph means without requiring them to adopt Todo's product decisions.

## Decision

Ask whether another Logseq client must behave exactly the same to be compatible. If yes, the behavior belongs in logseq-graph. If it is instead a Todo product decision, keep it in logseq-todo.

Parsing, queries, task and property reads and writes, `collapsed::`, card detection, and SM-5 scheduling belong in logseq-graph. Today/Upcoming grouping and sorting, completion history, the MCP server and sidecar lease, the review UI, and the updater stay in logseq-todo.

## Consequences

Missing Logseq semantics are implemented once in logseq-graph. Todo consumes those semantics without making its product policy part of the shared engine.
