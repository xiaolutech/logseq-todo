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
