# MCP design for Logseq Todo

Status: Draft for review — branch `mcp`
Scope: the complete MCP feature for the two use cases below. **No UI work** is included.

## 1. Use cases (the reason this MCP exists)

1. **Read and advise.** The local AI reads the tasks the user currently needs to do and enough
   context to understand each task, then gives advice.
2. **Write back progress.** While working on a task, the AI promptly records stage completions as
   child bullets of that task.
3. **Inspect a page.** The user asks what tasks live on a given Logseq page (or journal day).
4. **Align coding work with Logseq (a main scenario).** While developing a task in a repo such as
   `github.com/xiaolutech/logseq-todo`, the AI locates the corresponding Logseq page, reads its
   tasks, finds related tasks across the graph, reads the relevant task's context, advises whether
   a task is missing, and — after the user confirms — writes a stage completion back as a child
   bullet. Related context includes links: `[[page]]` references, pages that link back, and
   resolved `((block))` references.

Every tool below exists to serve one of these four. Nothing else is in scope.

## 2. Decisions

| Question | Decision |
| --- | --- |
| Transport | MCP 2026-07-28 only, newline-delimited JSON-RPC over stdio |
| Server location | Inside the running GUI client; local socket + stdio bridge in the same binary |
| Writer | The app's existing single command queue; MCP requests are commands |
| UI | Not implemented. Existing draft protection stays as-is; no new markers, prompts or undo rules |
| Tools | `list_current_tasks`, `list_page_tasks`, `search_tasks`, `search_pages`, `get_task_context`, `append_progress`, `create_task`, `start_task`, `complete_task`, `claim_task`, `heartbeat_task`, `release_task` only |
| References | `id:<uuid>` for a block that states a durable `id::` (Logseq's own), `ephemeral:<uuid>` for one that does not |
| Provenance | None. No `source::`, no `op::`, no `id::`: the graph holds the task, not a record of who wrote it |

### Non-goals

DB graphs, deleting/moving existing blocks, replacing any existing text, changing dates, arbitrary
properties, network transports, and a second Markdown parser. A server that runs when the app is
closed was a non-goal here; ADR-0014 admits it as `--mcp-serve` over stdio. Progress notes stay additive and never overwrite user prose.

Creation is now in scope, one block at a time: a page, a journal day, or a child of an existing
task. It amends ADR-0003, which had reserved task and subtask creation to Logseq, because an agent
that can start and finish a task but not record one it found missing leaves the user to retype it.

Editing and deleting an existing bullet was in scope for a while, for notes only, and is
withdrawn. Nothing on the surface has ever called it: over the two days the server has been wired
into a client, `get_bullet`, `edit_bullet` and `delete_bullet` took zero calls while the nine tools
that serve the use cases took 134. A note with the wrong wording is answered by a correcting note,
which is what the write already allows; the duplicate a retried call can leave is cleaned up in
Logseq, where the user's own edit belongs. The cost was not only surface: removing the three tools
also removes a reference spelling, a version token, three refusal codes and the multiline rules
from `get_task_context` and `append_progress`, and 13 of the 32 tool tests.

Replacing a task's text, changing dates, moving blocks and arbitrary property writes stay out.

Status writes are compare-and-set and few on purpose. `start_task` moves `TODO` to `DOING`;
`complete_task` marks a task done (`DONE`, through the app's own completion rules). `LATER` and `NOW`
are the user's other workflow and this surface never moves a task into or out of them. There is no
tool that puts a task back: `pause_task` is gone, because two agents that both read `TODO` would
otherwise let one write `DOING` and the other silently write `TODO` back, and an agent must not undo
work it did not do — that is the user's call, in the app.

Every status write carries `expected_status`, the marker the caller read, so the write happens only
while the task still carries it. Two agents that both read `TODO` and both call
`start_task(expected_status: "TODO")` therefore produce exactly one `changed: true`; the other gets
`conflict_state` with `current_status`, writes nothing, and re-reads if it still wants to act. The
marker spelling is case-insensitive (the library's `TaskMarker::parse_dsl`), and a status the tool
has no step for is refused with `wrong_status`, which also carries `current_status`.

Ownership sits on top of compare-and-set. `claim_task` takes a machine-local lease on one task and
answers a `fencing_token`; `heartbeat_task` keeps it alive and `release_task` gives it back. While a
lease is live, the three Markdown writes (`append_progress`, `start_task`, `complete_task`) refuse
with `lease_held` unless the call carries the token, and a token that is not current refuses with
`fencing_rejected`; a token supplied when no lease is live is ignored, so a client that never claims
keeps the behaviour above. The lease lives in the sidecar ADR-0015 describes, never in the graph. It
is bound to the task's reference, so a task whose reference no longer resolves — an idless block
rewritten, moved or merged under the lease — answers `anchor_missing` instead of the write guessing
which block took its place.

## 3. Architecture

```
AI client ──stdio JSON-RPC──▶ logseq-todo --mcp-stdio (bridge)
                                   │ local socket (token-authenticated)
                                   ▼
GUI process: MCP server ──Command::Mcp──▶ one command queue ──▶ TaskStore / logseq-graph
                                                    ▲
                                                    └── file watcher / Logseq / git / iCloud
```

- The GUI client opens a loopback TCP socket at startup, on port 41234 unless the settings
  name another (`0` asks for a free one). Changing the port or token closes that socket and opens the next one in the
  same process, so a fixed endpoint needs no restart. The address, a
  per-launch salt and an HMAC-SHA256 proof of the token under that salt are written to
  `mcp-endpoint` in the app's config dir with `0600` permissions; the bridge sends the proof
  before any request. The token itself never reaches that file, so a credential captured from a
  stale endpoint names a launch that has ended and cannot open the next one. Only local processes
  can connect, and only ones that can read the user's config.
- `logseq-todo --mcp-stdio` is the bridge: no GPUI window, no graph logic. It reads one JSON-RPC
  message per stdin line, forwards it over the socket, and writes each response as one stdout
  line. Logs go to stderr. The relay is dumb; method dispatch stays in the GUI process.
- Code is layered by concern: `src/mcp/protocol.rs` (JSON-RPC framing and tool declarations),
  `src/mcp/tools.rs` (tool execution over the task model), `src/mcp/transport.rs` (socket and
  stdio bridge), `src/mcp/mod.rs` (facade), `src/ui/command.rs` + `src/ui/session.rs` (queue
  integration), `src/tasks/store.rs` (graph reads and the append write) and `src/sidecar.rs`
  (leases and fencing beside the graph, ADR-0015).
- Because the server lives in the GUI process, **all reads and writes go through the existing
  command queue** (`src/ui/command.rs`, `src/ui/session.rs`). There is no second `Graph`, no second
  writer and no cross-process lock to reason about. If the app is closed, the MCP endpoint simply
  does not exist.

### Command queue integration

Add a `Command::Mcp` variant carrying a tool kind, validated arguments and a reply channel
(`async_channel::Sender<Result<serde_json::Value, McpError>>`). Rules:

- MCP commands are FIFO like `Edit`, never coalesced with each other or with a `Refresh`.
- An `Open` discards queued MCP commands for the previous graph **after replying with a
  "graph changed" error**, so a request never hangs.
- A request issued before a graph is open gets a structured `isError` result.
- The worker handles MCP reads against `self.tasks`/`self.store` and MCP writes with a fresh
  `store.list(today, true)` before resolving the target id, so a stale id never places a child
  in the wrong block.
- GPUI is never given JSON-RPC or Markdown to parse; the MCP module converts library results into
  tool results at the boundary.

## 4. Tools

### Staged refinement

Phase 1 ships only what the two main scenarios need, so early tests do not drown the AI in
context: `keywords: string[]` with AND matching across title/page/tags/outline for the search
tools, and base task context (fields + `ancestors` + `outline` + `tags`) for `get_task_context`.

Phase 2 is evidence-driven, not built up front: typed keyword syntax (`#tag`, `[[page]]`, quoted
phrases), page `keywords::` / `alias::` property matching, and turning the enrichment flags on by
default. Phase 1 defines the flags (`search_pages.include_backlinks`,
`get_task_context.include_references`, `include_backlinks`, `include_siblings`) but leaves all of
them `false`, so the code path exists without injecting the context. Each phase-2 item needs a test showing the AI actually needs it; none changes the storage
format, so enabling one later is additive.

### `list_current_tasks` — read

Input: optional `keywords: string[]` (default empty, matched against title and page by the existing
`TaskSearch`).

Output: an array of:

```json
{
  "id": "ephemeral:…",
  "title": "…",
  "status": "IN-PROGRESS",
  "priority": "A",
  "page": "Studio",
  "journal_date": "2026-12-03",
  "scheduled": "2026-12-03",
  "deadline": null,
  "views": ["Today"],
  "child_count": 2
}
```

`id` is the task block's reference: `id:<uuid>` when the block states a durable `id::`,
`ephemeral:<uuid>` when it does not. An ephemeral reference names its block, not the page it was read
from: writing to other blocks, reading again and restarting leave it valid, and it expires only when
that block's own text changes, the block is deleted, or an edit makes the page's alignment ambiguous
(logseq-graph ADR-0019). A caller that gets `stale` lists again rather than reusing the reference.

Membership: `View::Today.includes(task, today) || View::Overdue.includes(task, today)`, using the
app's clock and its existing view policy (`src/tasks/view.rs`). `View::Today` already includes all
working statuses regardless of date, so "current" means today's work, overdue work and work in
progress. Grouping and order come from `src/presentation.rs`, not from a new rule.

The AI calls this first to learn each task's reference.

### `list_page_tasks` — read

Input: `page` (required) and optional `include_done` (default `false`).

`page` accepts either a page name or an ISO journal date:

- a page name is matched with the library's `page_name_key` folding, the same rule the app uses
  everywhere else, so `Studio` and `studio` address the same page; a repo-style spelling such as
  `logseq-todo` is also matched against `Logseq Todo` by treating `-`, `_`, `/` and `.` as spaces;
- an ISO date (`2026-12-03`) matches a task by its `Task::journal_date()`, i.e. the journal page the
  task was written on, not by a guessed filename spelling.

Output: tasks on that page with the same fields as `list_current_tasks`, plus `depth` from
`presentation::task_hierarchy` so nested tasks stay in their original hierarchy. Done/canceled
tasks are omitted unless `include_done` is true. Results are source-ordered.

This is a read over the already-loaded task list; it needs no extra graph query, so it is as cheap
as `list_current_tasks`.

### `search_tasks` — read

Input: `keywords: string[]` (required), optional `include_done` (default `false`).

Searches across all pages for tasks whose **title, page name, tags or outline bullets** contain all
keywords (case-insensitive). Keywords are also compared with `-`, `_`, `/` and `.` treated as
spaces, so a repo name such as `logseq-todo` finds a page named `Logseq Todo`. Outline matching is
what makes "related tasks" work: a task whose child bullet mentions `stdio` is found even when its
title does not. Each result carries the id, title, status, page, a short matching snippet and which
field matched, so the AI can tell a page hit from a context hit.

Two jobs:

- **Page discovery**: a repo name such as `logseq-todo` is a valid query; results reveal the actual
  Logseq page name, which can then be passed to `list_page_tasks`. The user can also supply a page
  name directly, skipping this step.
- **Related work**: query `MCP`, `stdio`, etc. to find tasks elsewhere that overlap with the work
  at hand.

It reads the app's loaded task list and each task's cached `outline()`/`tags()`, so a child bullet
mentions are searchable without a second graph query; the snippet is cut from the matching task
text. A future phase may switch to the library's bounded `Graph::search` if non-task blocks need
to be searched too. It is a read; no write path is involved.

### `search_pages` — read

Input: `keywords: string[]` (required), optional `limit` (default 20) and `include_backlinks`
(default `false`).

Returns pages whose **name** matches all keywords, using the library's `page_name_key` folding
and the same separator treatment as `list_page_tasks`. Each result carries the stored page name
and its journal date if any. When `include_backlinks` is true, it also carries up to three
backlinks (`Backlink::page` + `Backlink::text`) from `Graph::reads().backlinks(name)`.

This is the page counterpart of `search_tasks`: the former answers "which page is this?", the
latter "which tasks mention this?". Both are read-only over the app's store.

### `get_task_context` — read

Input: `task_id` (required); optional `include_references`, `include_backlinks` and
`include_siblings`, all default `false`.

Output: fields from `list_current_tasks`, plus:

- `ancestors` — parent titles from `Task::ancestors()`;
- `outline` — the source-ordered child blocks from `Task::outline()`, each with its text, nesting
  level and, for a nested task, its `task_id` and status. `text` is a one-line preview: what the
  list shows, not the block's full bytes. A note is read, never written, so it needs no reference
  of its own — only the task being appended to does;
- `tags` from `Task::tags()`;
- when `include_references` is true: `[[page]]` refs and `((uuid))` block refs from the task text
  and its outline bullets via `content_links()`, each block ref resolved with
  `Graph::resolve_block_ref` into `{status: found|missing|ambiguous, page, text}`;
- when `include_backlinks` is true: pages that reference the task's page through `[[...]]`, from
  `Graph::reads().backlinks(page)`, each with the referencing page name and its earliest
  referencing block's text;
- when `include_siblings` is true: sibling tasks on the same page (id, title, status).

The library exposes page-level backlinks and outgoing block-ref resolution, but not "which blocks
reference this block" as an inverse read. The design does not invent one; page backlinks plus
resolved outgoing refs are the available inverse context.

Nested tasks keep their own ids, so the AI can drill down with another `get_task_context` call.
A child the app appended reads like any other bullet: nothing marks it as agent-written.

### `append_progress` — write (additive)

Input:

```json
{
  "task_id": "ephemeral:…",
  "text": "2026-12-03: review copy drafted, waiting on legal"
}
```

`task_id` is a task reference in either spelling: `id:<uuid>` for a task whose block states a
durable `id::`, `ephemeral:<uuid>` for one that does not. An ephemeral reference names its block:
a write to a neighbouring block leaves it valid, and it expires when that block itself changes or is
deleted.

`text` is one line and must stay a plain note once `id::` is added below it, so a marker-only
line such as `DONE` is refused before anything is written instead of becoming a task nobody
asked for. There is no idempotency key: a repeated call is a repeated note, and the caller
is expected to read the outline before retrying. A call that still passes the retired `op_id` is
refused with `invalid_arguments`, as is the same key on `create_task`, so an old client is not
silently given a duplicate.

Behaviour:

1. Resolve `task_id` against a freshly listed task set, matching the reference spelling the read
   returned. A reference that no longer names a task answers `stale`; the caller lists again.
2. Append one child with `Graph::insert_block(MoveTarget::LastChildOf(selector), text)`, using the
   selector the read already carries. No property is written on either block: the parent keeps
   whatever `id::` it had, and the new block is the caller's text and nothing else. It is one
   version-checked write inside one queue command, under the app's normal single writer; no
   upstream `logseq-graph` change is required.
3. On `WriteError::StaleVersion`, re-list once, re-resolve, and retry once; if it still conflicts,
   return a conflict result with `isError: true`. Never silently drop a write.
4. Return the new child's reference as `ephemeral:<uuid>` — the projection-scoped identity of the
   revision this write committed (ADR-0012 in `logseq-graph`) — and `parent_id`, the parent's
   reference in the same spelling. The evidence that the note landed is the parent's outline on the
   next read, not the reference: nothing on this surface writes to a note after it is appended.

The tool never edits the parent's text, status, dates or any other block, and no tool on the
surface edits an existing block at all. There is deliberately no `set_status`, `set_property`,
`set_title`, `move`, `edit_bullet` or `delete_bullet`.

### `create_task` — write (new block)

Input: `title` (required), then exactly one of `page` or `parent_task_id`, plus optional `status`
and optional `section`.

`page` accepts a page name or an ISO date. A date is resolved to the page the graph already keeps
for that day, or the day's journal file is created through `Graph::create_journal`, so the file
name comes from `:journal/page-title-format` rather than a guess; a page name is created through
`Graph::create_page` when the graph has no such page yet. `parent_task_id` inserts the task as the
last child of that task instead, through the same path `append_progress` uses.

`section` names a top-level bullet on the page: the new task becomes that bullet's last child, and
the answer's `section` is the name used. With a page or journal date and no `section`, the default
is `todos`; an explicit `""` or `null` asks for the page root and answers `section: null`. The name
has to match the trimmed first line of a top-level block exactly (properties such as
`collapsed:: true` are not part of the name), and a page with no such bullet is left alone — the task falls back to the
page root and answers `section: null` rather than creating the section. `section` alongside
`parent_task_id` is `invalid_arguments` and writes nothing.

`status` is one of `TODO` (the default), `DOING`, `LATER`, `NOW`, `WAITING` or `WAIT`; `DONE` and
`CANCELED` are refused, because a task created already finished is almost always a mistake. The new
block carries no `id::` and no other property; the answer's `id` is its `ephemeral:<uuid>`
reference, which expires when the page's bytes change again. A retried call creates a second task,
so the caller reads the page before retrying.

### `start_task` — write (status only, compare-and-set)

Input: `task_id` and `expected_status` (both required).

`expected_status` is the Logseq marker the caller last read — `TODO`, `DOING`, `LATER`, `DONE` and
the rest of `TaskMarker`, in any casing. The call resolves the id against a freshly listed task set
and then compares:

- the task no longer carries `expected_status` → `conflict_state`, carrying `current_status` and
  `expected_status`, with no byte written. This is the answer a caller that lost a race gets, and
  the answer a blind retry gets too, which is what makes a retry safe. Statuses compare the way the
  app compares them, so the alias spellings it folds together (`WAIT`/`WAITING`,
  `CANCELED`/`CANCELLED`) are one status and an alias is never reported as a lost race;
- the task is `DOING` already → `changed: false`, no write, so a caller that re-read and re-sent the
  same status is not punished for it;
- the task is `TODO` → written to `DOING`, answering `changed: true` and the id the task has after
  the write;
- anything else (`LATER`, `NOW`, `WAITING`, `DONE`, `CANCELED`) → `wrong_status` with
  `current_status`, and nothing is written.

Only `TODO → DOING` is a transition here. `LATER`/`NOW` stay the user's own workflow, so this tool
never turns one into the other and cannot introduce a `NOW` the user did not set. The write uses the
same `Change::Status` path the keyboard shortcut uses, through the same single queue, so external
edits still conflict-check and the undo stack is invalidated the way a UI status change does. No
status tool touches text, dates, priority or properties.

### `complete_task` — write (status only, compare-and-set)

Input: `task_id` and `expected_status` (both required).

Marks the task `DONE` through `Change::Complete`, the same path as the `x` shortcut, after the same
compare-and-set check: a task that no longer carries `expected_status` answers `conflict_state` with
`current_status` and is untouched.

That `Change` is a toggle, so the tool guards both ends itself: a task whose `expected_status` is
`DONE` answers `changed: false` instead of reopening, and a `CANCELED` task answers `wrong_status`
with `current_status` instead of being revived. A caller has to read `DONE` before it can ask for
completion again, which is exactly the re-read a repeat should cost.

A repeating task is not left `DONE`: the write advances it to its next occurrence, so the answer
reports the status that was actually stored and sets `recurring: true`. A retry with the status the
caller read then answers `conflict_state` rather than completing the following occurrence, so a
retried call can no longer finish two occurrences by accident.

### `claim_task` — ownership (sidecar only)

Input: `task_id`, `actor_id` and `pid` (required), optional `worktree` and `ttl_sec` (default 120
seconds).

The task is resolved the way `get_task_context` resolves one — the id against the list the read
returned, with the app's recorded remaps — so a claim names a task the caller has actually seen. A
`DONE` task is refused with `wrong_status`, because a finished task is nobody's to write.

The claim writes no Markdown. It takes a lease in the graph's sidecar and answers
`{lease_id, fencing_token, task_id, anchor, expires_at}`: the token every write to that task has to
present while the lease is live, and `anchor`, the task's reference as the claim took it (the same
string as `task_id` when the caller used the canonical spelling). A second claim on a live lease
answers `lease_held` with `expires_at`; an expired lease is reclaimed by the next claim. The fencing
counter never goes back — a late write from the old token stays rejected — and deleting the sidecar
expires every lease, so a machine without that file stops being an authority (ADR-0015).

### `heartbeat_task` — ownership (sidecar only)

Input: `lease_id` and `fencing_token` (required), optional `ttl_sec`. Extends a live lease and
answers `{lease_id, fencing_token, expires_at}`. A token that is not current, or a lease that
already expired, answers `fencing_rejected` with `current`; an unknown lease answers `not_found`.
Touches no Markdown.

### `release_task` — ownership (sidecar only)

Input: `lease_id`, `fencing_token` and `reason` (required). Deletes the lease and answers
`{released: true}`. The reason is kept in the local audit, and the fencing counter is not
decremented: the next claim takes the next token.

### `fencing_token` on the Markdown writes

`append_progress`, `start_task` and `complete_task` accept an optional `fencing_token`. With no live
lease on the task the field is ignored and the write behaves exactly as documented above. With a
live lease and no token the write answers `lease_held`; with a token that is not current it answers
`fencing_rejected`; with the current token it proceeds. The anchor presented is the task's reference
as the write resolves it now, so a task whose reference no longer resolves under the lease answers
`anchor_missing` before any byte is written. Reads, `create_task`, and every other tool ignore
ownership.

### Tool annotations and errors

`list_current_tasks`, `list_page_tasks`, `search_tasks`, `search_pages` and
`get_task_context` are all `readOnlyHint: true`. `append_progress`:
`destructiveHint: false`, `idempotentHint: false`. `start_task` and `complete_task`:
`readOnlyHint: false`,
`destructiveHint: false`, `idempotentHint: true` — the hint is about the graph, and repeating a call
writes nothing; the repeat answers `conflict_state` because the status it names is no longer there.
`create_task` is the same but `idempotentHint: false`. `claim_task` and `release_task` are
`readOnlyHint: false`, `destructiveHint: false`, `idempotentHint: false`; `heartbeat_task` is the
same with `idempotentHint: true`. The ownership tools change only machine-local lease state, never
the graph.

Tool failures are reported in `CallToolResult` with `isError: true` and a structured reason under
`structuredContent.error`, which always carries `code` and `message` and, per code, the facts below.
The codes exist so a caller can decide between three behaviours — re-read, wait and retry, or stop —
without guessing from the message text.

| Code | Meaning | What the caller does |
| --- | --- | --- |
| `conflict_state` | The task no longer has `expected_status`; nothing was written. Carries `current_status` and `expected_status`. | Re-read the task and decide; the same call fails the same way on purpose. |
| `wrong_status` | The task has a status this tool has no step for (`LATER`/`NOW` for `start_task`, `CANCELED` for `complete_task`, `DONE` for `claim_task`). Carries `current_status`. | Stop; this tool will never do it. |
| `stale` | An address expired: the task id names no task any more, or the page it addressed moved on under the write. | List again and retry against what the graph holds now. |
| `lease_held` | A live lease on the task belongs to another claim, or the write carried no token while one is live; nothing was written. Carries `expires_at`, in Unix seconds. | Wait for it to expire, heartbeat your own lease, or claim after the holder releases. |
| `fencing_rejected` | The token is not the current one, or a heartbeat found the lease expired; nothing was written. Carries `current`, the token now in force. | Stop writing; re-read the task and claim it again. |
| `anchor_missing` | The block the lease was bound to was rewritten, moved or merged, so the task's reference no longer matches the anchor taken at claim time; nothing was written. | Stop; ask the user to re-bind the task, then claim what the graph holds now. |
| `store` | The machine-local sidecar could not be opened, read or written, so ownership cannot be decided. | Stop and report; the configuration directory or state file is what to fix. |
| `busy` | Another writer held the graph write lock for the whole wait budget, so nothing was read or written. | Retry the same call. |
| `write` | A write failed in a way no retry fixes, or a read failed for a reason that is not a race. | Stop and report it. |
| `invalid_arguments`, `invalid_text` | The call's inputs are unusable (a missing or unknown `expected_status`, both a page and a parent, a multi-line progress note, a marker where note text belongs, a missing `lease_id` or `fencing_token`). | Fix the call. |
| `not_found` | The named task or page does not exist in the loaded set, a durable `id::` names no block, or a lease does not exist on this machine. | Re-read before naming it again. |
| `partial` | `create_task` wrote the block but its reference was not read. | Do not repeat the create; inspect the page. |
| `unknown_tool` | The client called a name this server does not serve (for example the removed `pause_task`). | Fix the call. |

Every failure of a graph write also carries `write_state`: `unwritten` when the graph is exactly as
it was, `file_changed` when the bytes on disk may already hold the new text. It is the library's own
`WriteError::write_state()` answer (`logseq_graph::engine::WriteState`), not an inference from the
code — a `write` failure after the commit leaves the file edited, and telling the caller otherwise
would be a lie it cannot recover from.

`no_graph` (-32001) and `graph_changed` (-32002) are JSON-RPC errors rather than tool results: they
mean the request never reached a task. Results carry `resultType`, `content` and `structuredContent`
as required by 2026-07-28. `server/discover` advertises only `2026-07-28`; no `initialize`
compatibility path.

## 5. Conflict and freshness model

The single command queue is the only writer, so UI edits, refreshes and MCP writes are already
serialised. The remaining conflict sources are external editors (Logseq, git, iCloud):

- Reads use the app's task list, which the file watcher keeps current.
- Before a write, the command re-lists with `Freshness::CheckNow` and resolves the target id
  against current bytes.
- A status write is compare-and-set at the task level as well: the call re-checks
  `expected_status` against the freshly listed status and refuses with `conflict_state` before any
  byte is touched. Two MCP callers that read the same task therefore cannot both write, and a
  caller that read `TODO` cannot finish a task another agent already started. This is a check at
  the tool layer, not a lock: a write that lands between the re-list and the commit is still caught
  by the library's page-version guard below, which is why the two layers both stay.
- Ownership is the sidecar's, and it is checked before the graph is touched: a write under a live
  lease must carry the current fencing token, and a task whose reference no longer matches the
  anchor taken at claim time (rewritten, moved or merged) is refused with `anchor_missing` instead
  of being guessed at. With no live lease the write path is the one above, unchanged.
- `logseq-graph` guards each commit with the page version; a mismatch refuses the whole commit
  and carries the current snapshot, which is what makes the one bounded retry safe. MCP reports
  that refusal as `stale` (re-read), a held write lock as `busy` (retry), and every other failure
  as `write` (stop).
- The watcher then observes the app's own write and `reload_paths` answers `None` when the
  projected baseline is unchanged, so no refresh loop is introduced.
- An unsaved user draft is already protected by `apply_external`/`external_draft`; MCP adds no
  new draft path because its only text write appends a child block, which no editor holds.

## 6. Acceptance criteria

- `docs/adr/` gains a decision record allowing append-only child creation from MCP; ADR-0003 is
  amended where it reserves task and subtask creation to Logseq. ADR-0005 is extended for
  `Command::Mcp`. No other ADR changes.
- The twelve tools are exposed over stdio through the bridge and answer `server/discover`,
  `tools/list` and `tools/call` with 2026-07-28-shaped results.
- Unit tests: tool input validation; "current" membership uses the app's view policy; context
  output includes ancestors, nested task ids and tags, and enrichment flags default to false;
  page-name folding and journal-date matching for `list_page_tasks`; keyword AND matching with
  separator folding for `search_tasks`/`search_pages`; link extraction, `((block))` resolution and
  page backlinks behind the opt-in flags in `get_task_context`; no bookkeeping property in the graph;
  a marker-only progress note refused before any byte is written;
  stale-version retry; status compare-and-set (two callers that read the same status produce one
  write, the other `conflict_state` with the bytes unchanged; `pause_task` is not on the surface);
  lease ownership (a second claim is `lease_held`, a write with no token while leased is
  `lease_held`, a stale token is `fencing_rejected`, heartbeat then release then re-claim advances
  the token, a rewritten task is `anchor_missing`, and a token with no lease is ignored — each
  refusal leaves the bytes untouched);
  the failure-code mapping (`stale` / `busy` / `write`) with `write_state`; `graph_changed` reply
  instead of a dropped request; the withdrawn note tools (`get_bullet`, `edit_bullet`,
  `delete_bullet`) and `pause_task` absent from `tools/list`.
- Integration test: two processes' worth of traffic against a fixture graph — a UI edit queued
  between an MCP read and an MCP append — verifying the append lands under the right task and no
  write is lost.
- Smoke test: with the GUI running on a fixture graph, `logseq-todo --mcp-stdio` lists tasks,
  reads one context and appends a progress bullet; the bullet appears in the graph file as the
  caller's text and nothing else.
- `mise exec -- just check` passes (fmt, clippy, tests, build).
- No changes to `src/ui/` rendering, locale files or `src/ui/tests/` expectations.

## 7. Open implementation details (decidable without another design round)

- Socket path and token file names, derived from `src/paths.rs` like the other app files.
- Whether the bridge is implemented as an early branch in `main.rs` or a small `bin/` target that
  reuses a shared relay module. Recommendation: early branch in `main.rs`, same binary.

## 8. References

- MCP spec 2026-07-28: <https://modelcontextprotocol.io/specification/2026-07-28>
- stdio transport: <https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio>
- `logseq-graph` pinned revision: `edb9b986d62942b7286ac2863cfa026b5ee18448`
