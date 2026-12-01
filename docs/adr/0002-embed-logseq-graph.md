# ADR-0002: Embed logseq-graph for all graph access

Status: Accepted
Date: 2026-12-01

## Context

The task app and Logseq tooling need to agree on how Markdown projects into pages, blocks and tasks.

## Decision

Use logseq-graph as an embedded Rust library for graph reads and writes. Do not invoke its CLI or query its database directly. Markdown parsing and indexing belong to logseq-graph.

## Consequences

Graph capabilities depend on the library's public API; missing graph capabilities should be addressed there rather than reimplemented in the app.
