# ADR-0004: Keep graph logic out of GPUI

Status: Accepted
Date: 2026-12-01

## Context

Desktop rendering and interactions should not need to understand Markdown or how the graph stores blocks.

## Decision

The task module owns graph access and converts library results into task data. GPUI renders that data, localizes display text, and dispatches user actions; it does not parse Markdown, construct graph queries, or write graph files.

## Consequences

Graph behavior can be verified against synthetic fixtures without launching GPUI.
