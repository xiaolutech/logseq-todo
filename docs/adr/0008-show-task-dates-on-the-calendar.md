# ADR-0008: Show each task date on the calendar

Status: Accepted
Date: 2026-12-02

## Context

Planning lists group a task by its earliest planning date. On a calendar, a later deadline still matters.

## Decision

Show scheduled dates and deadlines on their respective days. When both dates fall on the same day, show one entry marked as a deadline. With neither set, use the same effective date as the planning views: the journal day, if any.

## Consequences

A task may appear on two dates, but both entries open the same task. The month grid is the whole view: a day popover shows entries that do not fit in the grid, and task editing uses the existing detail pane.
