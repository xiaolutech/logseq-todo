# ADR-0012: Embed an MCP server in the GUI client

Status: Accepted
Date: 2026-12-03

## Context

A local AI assistant needs to read the tasks the user currently has to do and to write stage
completions back as child bullets while working on a task. Giving the assistant raw file access
would create a second writer, and a separate server process would duplicate the app's graph index
and conflict handling.

## Decision

The GUI client hosts the MCP server itself and exposes it on a loopback socket protected by a
per-install token. `logseq-todo --mcp-stdio` is a stdin/stdout relay to that socket; it contains no
graph logic. The client speaks only MCP 2026-07-28.

Every MCP request becomes a `Command::Mcp` on the single queue from ADR-0005, so the app is the only
writer and the assistant never edits Markdown directly. The tool surface is deliberately narrow:
`list_current_tasks`, `list_page_tasks`, `search_tasks`, `search_pages`, `get_task_context` and
`append_progress`. Reads come from the app's loaded task model and the embedded library's fact
reads; the only write appends one child bullet under an existing task, with `id::` and nothing else.

Keywords are `string[]` with AND matching. Richer keyword syntax, page-property matching,
link-heavy context and `create_task` are deferred until a test shows they are needed; enrichment
flags ship disabled by default.

## Consequences

The assistant can align coding work with Logseq without a second writer or a second index. When
the app is closed the MCP endpoint does not exist. Appending a child is allowed to come from MCP
(amending ADR-0003); replacing text, creating tasks, deleting, moving and changing status or dates
remain outside the MCP surface. Tool failures are reported with `isError` in the MCP result, not as
protocol errors, so the assistant can correct itself.

## Amendment (2026-12-03)

`create_task`, `start_task`, `pause_task` and `complete_task` join the surface.

`create_task` is the one that widens the app rather than the MCP: it creates a block, on a page, on
a journal day, or under an existing task. It goes through `Graph::create_page`, `create_journal`
and `append_block`, so the journal file name still comes from the graph's own format and the single
writer stays the only writer. The block carries `id::` and nothing else. This amends ADR-0003, which
reserved task and subtask creation to Logseq.

 The first two are the two
directions of the app's single start/pause toggle (`presentation::work_status`): `TODO`↔`DOING` and
`LATER`↔`NOW`; the third marks a task `DONE` through the same `Change::Complete` the `x` shortcut
uses. Because that `Change` toggles, `complete_task` answers `changed: false` for a done task
rather than reopening it, and refuses a canceled one instead of reviving it. An agent that
begins work has to leave the task looking started to the user, and refusing to record that would
push it to edit the Markdown itself.

They write status and nothing else, through the same `Change::Status` path the `w` shortcut uses on
the single queue, so conflict checks and undo invalidation are unchanged. Any marker the toggle
cannot reach is refused with `wrong_status` instead of guessed at. Text, dates, priority,
properties, task creation, deletion and movement remain outside the surface.

## Amendment (2026-12-03, note bullets)

`edit_bullet` and `delete_bullet` join the surface, for notes only. An agent that writes a progress
note with the wrong wording, or writes the same note twice, otherwise has no way to take it back,
and the user is left to clean up in Logseq.

A note is addressed by the durable id its block states, resolved against a forced scan so a stale
id cannot address whatever moved into its place. A bullet whose text opens with a task marker is
refused with `wrong_target`: task text, status and dates stay with the task tools. `edit_bullet`
replaces the block's editable text through `PageCommit` and `PageOperation::EditText`, the same call
the app's own title editor makes; `delete_bullet` commits `PageOperation::UnwrapBlock`, so children
move up into the block's place. Both check the page version first and answer `stale` instead of
overwriting.

This narrows the sentence above that text replacement stays outside the surface: it now applies to
task text only. Moving blocks, changing dates, priority and arbitrary properties remain outside.

Both writes take a `version` token over the block's raw bytes, so an edit made in Logseq after the
caller last read the note answers `stale`. `get_bullet` joins the surface as a read: it returns a
bullet's full text and, for a note, that token, so a note outside any task outline can be reached
by its id and a multiline note can be read whole. A task outline lists only a one-line preview, so
it hands out no token for a multiline note, and `edit_bullet` refuses one with `multiline` rather
than drop the lines the caller never saw.

## Amendment (2026-12-03, no bookkeeping in the graph)

The provenance and idempotency properties are withdrawn: `append_progress` and `create_task` write
`id::` and nothing else, and neither tool takes an `op_id`. A call that still passes one is refused
with `invalid_arguments` before anything is written, rather than ignored into a duplicate.

The graph is the user's notes. `source:: agent` put a claim about the writer into every block an
agent created, unconditionally and with no setting to turn it off, and `source::` already means a
source URL elsewhere in the user's graph. `op::` stored a retry key the app itself never needed to
keep: it protects one retried call, then stays in the file forever, visible in every outline and
context read.

The cost is that a retried call is no longer idempotent: a second `append_progress` writes a second
note, and a second `create_task` creates a second task. Both are the caller's text under the
caller's control, and an agent that lost an answer can read the page before writing again. Nothing
the app does behind the user's back is worth a property the user did not write.

## Amendment (2026-12-03, ephemeral references)

`create_task` and `append_progress` now write no `id::` at all. The block a call creates or extends
is plain text; nothing in the file marks it as app- or agent-written. This withdraws the `id::` those
two tools wrote in the amendments above and follows the reasoning of the "no bookkeeping in the
graph" amendment: a property the user did not write is not the tool's to add.

What the caller gets back instead is an `ephemeral:<uuid>` reference — the projection-scoped
identity of the revision the write committed, from ADR-0012 in `logseq-graph`. It names that block
only until that page's bytes change again; after any later write to the same page the caller must
list again and use the fresh reference. `parent_id` is the parent task's reference in the same
spelling.

The expiry is per page, and it is not per read: the projection reuses the ids a page's rows already
hold while that page's content fingerprint is unchanged, so an id survives any number of reads, a
restart, and a write to a different page. What expires it is a write to its own page, because
replacing those bytes re-mints every ephemeral id on it — the library's granularity, not this
tool's choice.

`edit_bullet` and `delete_bullet` accept both spellings: `id:<uuid>` for a block that states a
durable `id::` (Logseq's own), and `ephemeral:<uuid>` for one that does not. A missing ephemeral
reference answers `stale`, not `not_found`: the caller held an observation that no longer names a
block, which is a different failure from naming an id that was never there. `append_progress`
answers `stale` the same way for a task reference that has expired.

The trade-off is the one this ADR already accepted for provenance. A durable id made a reference
survive arbitrary later edits; the user's graph is now untouched by the tool surface, and that
stability is bought with a re-list instead.

`edit_bullet` reads its answer back at the block's preorder on the page rather than through the
caller's selector, because replacing the page's bytes re-mints every ephemeral id on it. That is why
a successful edit is not reported as a conflict.

## Amendment (2026-12-03, a reference names its block)

The paragraph above that made an ephemeral reference expire on any write to its page no longer
describes the library. `logseq-graph` now decides identity per block, inside one pair of sibling
lists and inside subtrees that read identically and uniquely (ADR-0019 there), so a reference expires
when *its own block* changes, is deleted, or falls into an edit the page cannot resolve — not because
a neighbour was written.

For this tool surface that removes the re-list between writes: `append_progress` can be called twice
on one task reference, and a note it just appended stays addressable for the next call, without
listing the page again. `stale` keeps its meaning and gets wider use: it is now also the answer when
the graph refuses a write because the page moved on underneath the caller (a stale page, not a stale
block), so a caller that sees `stale` still lists again — the code says "your view is out of date",
not "your id was wrong".

An ephemeral reference is a handle on a block, not on its subtree. A task whose own text is unchanged
keeps its id even when its children change, so a caller that acts on a whole subtree must read that
subtree again rather than trust the id alone.

`edit_bullet` still reads its answer back by preorder, for a different reason than before: the write
changes the block's own text, and a block whose own text changed is a different block under the new
rule, so its ephemeral id is replaced and the new one is what the caller gets back.

## Amendment (2026-12-04): status writes are compare-and-set, and `pause_task` is gone

`pause_task` is removed. Two agents that both read `TODO` would otherwise let one write `DOING` and
the other write `TODO` back, and undoing a start is the user's call in the app, not something an
agent may do to work it did not begin. `start_task` and `complete_task` each require
`expected_status`, the marker the caller read, and write only while the task still carries it: of two
callers that read the same `TODO`, exactly one gets `changed: true`, and the other gets
`conflict_state` with `current_status` and no byte written. This supersedes the toggle paragraph in
the 2026-12-03 amendment above.

`start_task` also stops at `TODO` → `DOING`. The `LATER`↔`NOW` half of the toggle described there is
no longer reachable from this surface, so an agent cannot manufacture a `NOW` the user did not set; a
task in either status is refused with `wrong_status` and its `current_status`.

The refusals are codes a caller can act on rather than one `stale` for everything: `stale` means
re-read, `busy` means retry, `conflict_state` means someone else got there first. A failed graph
write also carries `write_state`, because a write can fail after the file was already replaced. The
note tools keep their own codes (`ambiguous`, `wrong_target`, `multiline`, `not_found`), which a
single write-failure code would otherwise swallow.
