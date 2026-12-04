# ADR-0015: Keep machine-local coordination state beside the graph

Status: Accepted
Date: 2026-12-04

## Context

The graph is a shared knowledge base: a Markdown directory that iCloud, Git and Logseq Sync carry
between machines and people. The facts needed to decide *who may write* are not knowledge. A lease
that expires, a fencing counter, the idempotency key of a retried call, the record that an agent
wrote a line — none of them can be rebuilt from Markdown, and none of them mean anything on another
machine.

Today the app has no ownership at all: two MCP clients that both read the TODO list can both write
successfully. ADR-0012's single-writer rule holds inside one process, and ADR-0014 already makes two
processes over one graph ordinary. A lease scheme therefore needs a home, and the two homes that
already exist — the graph directory and logseq-graph's SQLite index — are both the wrong one.

## Decision

Machine-local coordination state lives in a sidecar outside the graph, never inside it.

- The sidecar holds leases (`claim`, `heartbeat`, `release`), fencing counters, idempotency keys and
  the audit of who wrote what — and nothing that Markdown can already answer.
- It lives under `config_dir()`, one database per graph, keyed by the same SHA-256 of the graph root
  that `src/paths.rs` already uses for its cache and activity file names. The key rule is reused;
  the directory is not, because this is state rather than cache: losing `cache_dir` is allowed,
  losing leases must be an event someone can see. `config_dir` is already where the machine keeps
  its own facts about a graph — the MCP endpoint file in `src/mcp/transport.rs` lives there.
- It is SQLite with WAL, and every claim is one `BEGIN IMMEDIATE` transaction: the task has no
  unexpired lease → insert the lease, advance the fencing counter, commit → only then touch
  Markdown. Sidecar first, file second. A file write that fails leaves a lease the Reconciler
  reclaims; the reverse order publishes a write nobody owns.
- Markdown gains not one byte. No `id::`, no `source::`, no `op::`, no `key:: value` machine
  property of any kind — not for leases, fencing, idempotency or audit. What the app may write is
  what a person could have written: the Logseq status markers and a human-readable progress line.
  Reading an `id::` that Logseq assigned stays legitimate (ADR-0006); minting one for bookkeeping
  does not.
- The failure direction is deliberate: deleting the sidecar expires every lease. A machine that
  loses its coordination state must stop being an authority rather than keep trusting a stale one.

Cross-machine coordination is out of scope. A lease is a statement about processes on one machine;
two machines writing one graph is a sync problem, and it belongs to logseq-graph's own ADR-0010,
not here.

## Rejected alternatives

- **Put it in the graph, as a file like logseq-graph's `write-intent.json`.** That journal belongs
  in the graph because it is graph state and must survive on whichever machine takes over; a lease
  belongs to the machine that granted it. Since the graph directory is synchronised out, a lease
  written there travels to machines that never granted it, and every other Logseq tool becomes a
  reader of our agent bookkeeping.
- **Reuse the logseq-graph index SQLite.** That database is by logseq-graph's own ADR-0002 kept in
  the cache directory and called "always deletable as a cache family"; a lease is not
  reconstructible, so storing it there would break the one property that makes the index safe to
  delete.
- **Write it into block properties.** It edits the user's Markdown permanently, appears in every
  `get_task_context` read through its `outline` field, and turns reverting the feature into a
  data-cleanup job.

## Consequences

Two GUI processes over one graph are allowed, so the sidecar must be correct without a single-writer
assumption: WAL and `BEGIN IMMEDIATE`, no in-process mutex standing in for the lock, and no PID
liveness check trusted as the only expiry rule. It must also not duplicate the graph's write lock —
that lock serialises file writes, the sidecar records ownership and fencing, and neither answers the
other's question.

The Reconciler reclaims leases whose heartbeat stopped, and it is allowed to reclaim more than
strictly necessary: a lease released late is a delay, a lease held forever is a deadlock. Fencing is
what makes reclamation cheap — a writer holding a stale token is refused, not repaired.

Losing the right to write `id::` costs something: the sidecar has to name a task by page and content
fingerprint, and that anchor goes missing when a person rewrites, moves or merges the block. The
handling is to flag the task for a human to re-bind, never to guess.

This narrows ADR-0012 and its amendment, and ADR-0003's provenance sentence: `create_task` and
`append_progress` currently write `id::`, `source:: agent` and `op::` into the block. Those are
machine metadata by this ADR's definition, so idempotency moves into the sidecar and the properties
have to go. Until that change lands, ADR-0012's amendment contradicts this decision.

## Not decided here

- No `claim_next_task`. Handing work out is a product decision; `claim_task(task_id)` is the
  technical part.
- Not the spelling of refusal codes such as `PREEMPTED_BY_HUMAN`. Error codes belong to the MCP
  contract.
- Not the lease duration, heartbeat interval or Reconciler tick. Those are tuning.
- Not the graph-side primitives (an expected page version, a subscribe call). Those are
  logseq-graph's ADRs.
