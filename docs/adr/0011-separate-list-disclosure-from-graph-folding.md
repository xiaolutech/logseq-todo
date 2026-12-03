# ADR-0011: Separate list disclosure from graph folding

Status: Accepted
Date: 2026-12-03

## Context

Task lists need a compact overview, while a single-task page is a focused view of the Logseq outline. Sharing fold state would let browsing a list unexpectedly change the graph or let a graph fold hide useful list results.

## Decision

Task lists initially reveal only one child-bullet level. Further expansion and collapse belong to the current list view, ignore the graph's fold state, and never write to Logseq.

Folding on a single-task page belongs to the graph. Both task blocks and ordinary bullet blocks use Logseq's persisted fold state: collapsing writes `collapsed:: true`, and expanding removes the property. The state survives refresh and reopening. Folding an ancestor hides descendants without changing their own fold states.

The task store uses logseq-graph's fold operations through the serialized command queue. Presentation components emit fold intents; they do not parse or write graph properties. Conflicting writes are reported without overwriting external edits.

## Consequences

The two surfaces deliberately have independent fold state. List browsing is read-only; detail-page folding is an explicit graph edit. Changes to layout or list filters must preserve this boundary.
