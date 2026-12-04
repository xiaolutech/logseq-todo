# ADR-0015: Keep machine-local coordination state beside the graph

Status: Accepted
Date: 2026-12-04

## Context

The graph is shared Markdown, carried between machines and people. Who may write is not knowledge: a
lease, a fencing counter, a retry key is in no file. The app owns nothing — two MCP clients reading
one TODO list both write — because ADR-0012 holds one writer inside one process and ADR-0014 makes
two ordinary, so a lease needs a home outside the graph.

## Decision

Machine-local coordination state lives in a sidecar outside the graph: leases, fencing counters,
idempotency keys, the audit of who wrote what, and nothing Markdown can answer. It is SQLite with
WAL under `config_dir()`, one database per graph, keyed by the graph root as `src/paths.rs` keys its
cache files — state, not cache: losing cache is allowed, losing leases must be seen.

A claim is one transaction that takes the lease and advances the fencing counter before Markdown is
touched; sidecar first, file second, so a failed file write leaves a reclaimable lease rather than a
write nobody owns. Deleting the sidecar expires every lease, so a machine without coordination state
stops being an authority instead of trusting a stale one.

Markdown gains not one byte of the app's bookkeeping; reading an `id::` Logseq assigned stays
legitimate ([ADR-0006](0006-identify-tasks-by-a-stable-id.md)), minting one does not — idempotency
keys live here ([ADR-0016](0016-no-property-of-its-own.md)). Cross-machine coordination is out of
scope: two machines over one graph is logseq-graph's ADR-0010.

## Rejected alternatives

- **A file in the graph, like `write-intent.json`.** That journal is graph state and must survive on
  whichever machine takes over; a lease belongs to the machine that granted it, and a synchronised
  directory carries it where it was never granted.
- **The logseq-graph index SQLite.** logseq-graph's ADR-0002 calls it cache, always deletable; a
  lease is not reconstructible, so it would break what makes the index safe to delete.
- **Block properties.** They edit the user's Markdown permanently, show in every
  `get_task_context` outline, and make reverting the feature a data-cleanup job.

## Consequences

Two GUI processes over one graph are allowed, so the sidecar is correct without a single-writer
assumption, and it does not duplicate the graph's write lock: that lock serialises file writes, the
sidecar records ownership and fencing. The Reconciler reclaims leases whose heartbeat stopped, and
more than strictly necessary if needed — a late release is a delay, a lease held forever a deadlock
— and fencing makes that cheap: a stale token is refused, not repaired.

No marker of its own in the graph costs an anchor taken from graph content, lost when a person
rewrites, moves or merges the block; the task is flagged for a human to re-bind, never guessed.

## Not decided here

- No `claim_next_task`; `claim_task(task_id)` is the technical part, handing work out is product.
- Not refusal codes such as `PREEMPTED_BY_HUMAN`; those belong to the MCP contract.
- Not lease duration, heartbeat interval or Reconciler tick; those are tuning.
- Not graph-side primitives (a page version, a subscribe call); those are logseq-graph's ADRs.
