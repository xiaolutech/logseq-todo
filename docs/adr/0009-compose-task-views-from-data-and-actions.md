# ADR-0009: Compose task views from explicit data and actions

Status: Accepted
Date: 2026-12-02

## Context

Separating rendering into files left it coupled to `TodoApp`, constraining independent layout changes.

## Decision

Task items, details, calendar, sidebar and filters are GPUI components receiving explicit view data, control handles and typed action callbacks. Bindings adapt application state; components do not read `TodoApp` or perform graph IO.

The app owns editor lifecycle, selection, virtual-list state, undo and the existing command queue. Actions identify tasks by `TaskId` and reject callbacks from previous graph generations.

Reuse `gpui-component` for standard controls; custom GPUI rendering covers Logseq-specific content, status motion and virtualized layout, not duplicate generic widgets.

## Consequences

Views can change independently of graph/session logic, at the cost of maintaining explicit adapters.
