# ADR-0018: A row previews the subtree no other row shows

Status: Accepted
Date: 2026-12-09

## Context

A list row previews the bullets nested under its task, one indent step per level (ADR-0011 decides
how far that goes). A nested task block is not previewed as a bullet: it becomes a row of its own,
indented under its parent, because it has a status to show and a status to change.

That rule silently assumed a nested task and its parent always belong to the same view. Views are
decided per task, so they need not: a started parent is in Today whatever its dates, while an
undated child stays in Anytime, and a finished child belongs to the day it finished. Such a child
had no row in the view that listed the parent, and — being a task — no preview line either. The
row that mentioned it was the only place left to read the work under it, and that work was gone.

## Decision

`presentation::row_previews` composes a row's preview from the task's whole outline, leaving out
exactly the subtrees that have a row in the same list. A nested task with no row is previewed in its
place, at its own depth, carrying the row's controls: its circle completes it and its title enters
it, through the same command queue a row uses.

The preview and the rows therefore describe one outline once — never twice, and never with a hole.

## Consequences

A view that filters a child out of its own list no longer loses the content under it: it is read,
and acted on, under its parent. Row counts keep answering the view's own question, because a
previewed task is not a row; the sidebar and the list still agree. What a nested task looks like in
the preview is not a second row anatomy: it borrows the row's marker and controls, so the two cannot
drift apart.
