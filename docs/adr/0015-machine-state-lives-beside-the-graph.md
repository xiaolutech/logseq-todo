# ADR-0015: Keep machine-local coordination state beside the graph

Status: Accepted
Date: 2026-12-04

## Context

The graph is shared Markdown, synchronised between machines and people. Who may write is not
knowledge: leases, fencing counters and retry keys are in no file, and nothing owns a task, so two
MCP clients write it — ADR-0012 holds one writer per process, ADR-0014 two processes.

## Decision

Machine-local coordination state lives in a sidecar outside the graph: leases, fencing counters,
idempotency keys, the audit of who wrote what, and nothing Markdown can answer. It is SQLite with
WAL under `config_dir()`, one file per graph, keyed as `src/paths.rs` keys its cache files — state,
not cache: losing cache is allowed, losing leases must be seen.

A claim takes the lease and advances the fencing counter in one transaction before Markdown is
touched; sidecar first, file second, because the reverse publishes a write nobody owns. Deleting
the sidecar expires every lease: a machine without coordination state stops being an authority.
Markdown gains not one byte of the app's bookkeeping: an `id::` Logseq assigned stays legitimate to
read ([ADR-0006](0006-identify-tasks-by-a-stable-id.md)), minting one does not. A retried call's
key lives here, not in the file ([ADR-0016](0016-no-property-of-its-own.md)).

## Rejected alternatives

- **A file in the graph, like `write-intent.json`.** That journal is graph state; a lease belongs to
  the machine that granted it, and syncing would carry it where it was never granted.
- **The logseq-graph index SQLite.** logseq-graph's ADR-0002 calls it cache, always deletable; a
  lease is not reconstructible, so it would break what makes the index safe to delete.
- **Block properties.** They edit the user's Markdown permanently, show in every
  `get_task_context` outline, and make reverting the feature a data-cleanup job.

## Consequences

Two GUI processes over one graph are allowed, so the sidecar is correct without a single-writer
assumption and is not a second write lock. The Reconciler reclaims leases whose heartbeat stopped,
more than necessary — a late release is a delay, a lease held forever a deadlock — and fencing
makes that cheap: a stale token is refused, not repaired. With no marker of its own in the graph,
the sidecar anchors a lease to graph content, and that anchor goes missing when a person rewrites,
moves or merges the block; the task is flagged for a human to re-bind, never guessed.

## Not decided here

- No `claim_next_task`; handing work out is product, `claim_task(task_id)` the technical part.
- Not refusal codes such as `PREEMPTED_BY_HUMAN`; those belong to the MCP contract.
- Not lease duration, heartbeat interval or Reconciler tick; those are tuning.
- Not graph-side primitives (a page version, a subscribe call); those are logseq-graph's ADRs.
- Not cross-machine coordination; two machines over one graph is logseq-graph's ADR-0010.
