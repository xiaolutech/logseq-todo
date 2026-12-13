# ADR-0017: Keep finished work only in views that pin a day

Status: Accepted
Date: 2026-12-09

## Context

A view's completed section answers "where did this task go after it was finished". Today anchors a
completion in the day it happened; the planning views anchored it in the day the task was planned
for. For Today and Upcoming that day is bounded — one day, and one day per group across the Upcoming
window — so the section empties itself as those days pass.

Overdue and Someday are not a day. They are everything before today and everything past the Upcoming
window, so a completion anchored by its planned date never ages out: it stays for as long as the
graph exists. Overdue therefore listed every task ever finished, under a queue whose whole point is
"what is left", and the sidebar count — which counts active tasks — disagreed with the list below
it.

## Decision

A planning view lists finished work only when it pins a bounded set of days.
`View::lists_completed` states which views those are; Someday and Anytime list active work only.
A completion is anchored in the day it happened (Today) or in the day it was planned for
(Upcoming), never in an open range.

A task finished while one of those views is open keeps its row through the leave animation, so the
edit is not yanked out from under the pointer, and then it leaves the list.

## Consequences

Today counts only active overdue tasks in its overdue badge. Someday never grows with history:
what it shows is what is left. Completed is the historical record for DONE and CANCELED tasks,
grouped by activity; work finished today is also in Today.
