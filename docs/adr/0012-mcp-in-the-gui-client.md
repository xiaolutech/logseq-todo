# ADR-0012: Embed an MCP server in the GUI client

Status: Accepted
Date: 2026-12-03

## Context

A local AI assistant needs to read the tasks the user currently has to do and to write progress back
as child bullets while working on one. Raw file access would give it a second writer; a separate
server process would duplicate the app's graph index and conflict handling.

## Decision

The GUI client hosts the MCP server itself and exposes it on a loopback socket protected by a
per-install token. `logseq-todo --mcp-stdio` is a stdin/stdout relay to that socket and holds no
graph logic.

Every MCP request becomes a `Command::Mcp` on the queue from ADR-0005, so the app stays the only
writer and the assistant never edits Markdown directly. The surface is deliberately narrow, and
`docs/mcp-design.md` owns it: reads come from the loaded task model, and a write is one child note
under a task, a task of the caller's own, or a status.

## Consequences

The assistant can align coding work with Logseq without a second writer or a second index; when the
app is closed, the endpoint does not exist. Dates, priority, arbitrary properties, deletion and
movement stay outside the surface. Tool failures are `isError` results rather than protocol errors,
so the assistant can correct itself.

## Amendment (2026-12-04)

Tool lists, reference spellings and refusal codes are `docs/mcp-design.md`'s; this records only what
the ADR itself settles.

- **Creation and status.** `create_task` and the status writes join the surface, so task creation is
  no longer Logseq's alone (amending ADR-0003). A status write is compare-and-set: it names the status
  the caller read, and is refused when someone moved it first — two agents toggling one task back and
  forth is not a write either of them owns. For that same reason there is no pause: undoing a start
  is the user's call, not the agent's.
- **Notes.** Withdrawn: no tool edits or deletes an existing bullet. `get_bullet`, `edit_bullet`
  and `delete_bullet` served none of the use cases and took no calls while the rest of the surface
  was in use; a correction is another note, and a duplicate is the user's to remove in Logseq.
  Task text, status and dates stay with the task.
- **References.** A reference is a handle on one block, taken from a read. It expires when that block
  changes, so a caller that repeats a write reads again rather than trusting a name it minted; the
  granularity is `logseq-graph`'s (ADR-0019 there).
- **Bookkeeping.** Withdrawn: no `source::`, no `op::`, no `id::` on a block the app writes. ADR-0016
  holds the decision and what it cost.
