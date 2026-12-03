# ADR-0010: Date a task by its journal page

Status: Accepted
Date: 2026-12-03

## Context

Logseq users write TODOs in journal pages. That page is where the task entered the list, and it is
the only per-task date a Markdown graph offers: a file has a modification time, a block does not.

A deadline says "be done by", it does not say "work on it that day". The app took the earliest of
SCHEDULED and DEADLINE as the task's day and fell back to the journal day only when neither existed.
Writing a task in today's journal and giving it a deadline ten days out therefore pushed it out of
Today and off today's calendar cell, which lost the one date the graph actually recorded.

## Decision

A task's day is its SCHEDULED date, else the journal day of the page it is written on, bounded by an
earlier DEADLINE. The journal day therefore survives a deadline, while an explicit SCHEDULED date
still defers the task: it leaves Today until the day it is planned for.

The calendar shows each of those days as its own entry: the deadline with a flag, the plan with the
plain title, and the journal day dimmed with a pencil. Two kinds on one day collapse into the
stronger one — deadline over plan over journal day — so a day never lists the same task twice.

Today lists the day's own work: a task in progress, or one dated to that day (a deadline on that day
counts). Anything older belongs to Overdue, so Today no longer grows with every past journal task.

## Consequences

A task written in today's journal is in Today and on today's calendar cell, whatever its deadline.
A past journal day reads as overdue until the task is scheduled forward or completed, and moving the
block to another journal page moves its day. Because the calendar keeps the journal day, a task that
is rescheduled still shows when it entered the list.
