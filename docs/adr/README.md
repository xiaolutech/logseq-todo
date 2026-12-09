# Architecture decisions

ADRs record settled architectural decisions, one cohesive decision per file.
Use the title, status, date, context, decision, and consequences format below.

An ADR carries the ground a decision stands on, nothing else: what was rejected, what cost is
accepted. Facts the code or its tests own — tool lists, property names, defaults — are named by path
(`docs/mcp-design.md`, `src/`), never copied here; a copy cannot fail a build, so it drifts. A
decision the README, the code or another ADR already states is not repeated here: it is deleted.

| ADR | Decision | Status |
| --- | --- | --- |
| [0002](0002-embed-logseq-graph.md) | Embed logseq-graph for all graph access | Accepted |
| [0003](0003-limit-task-writes.md) | Limit writes to existing task status and content | Accepted |
| [0004](0004-keep-graph-logic-out-of-gpui.md) | Keep graph logic out of GPUI | Accepted |
| [0005](0005-route-graph-work-through-a-command-queue.md) | Route graph work through a command queue | Accepted |
| [0006](0006-identify-tasks-by-a-stable-id.md) | Identify tasks by a stable id | Accepted |
| [0010](0010-date-a-task-by-its-journal-page.md) | Date a task by its journal page | Accepted |
| [0011](0011-separate-list-disclosure-from-graph-folding.md) | Separate list disclosure from graph folding | Accepted |
| [0012](0012-mcp-in-the-gui-client.md) | Embed an MCP server in the GUI client | Accepted |
| [0014](0014-serve-mcp-over-stdio.md) | Serve MCP over stdio without the app | Accepted |
| [0015](0015-machine-state-lives-beside-the-graph.md) | Keep machine-local coordination state beside the graph | Accepted |
| [0016](0016-no-property-of-its-own.md) | Write no property of the app's own | Accepted |
| [0017](0017-completed-work-belongs-to-a-day.md) | Keep finished work only in views that pin a day | Accepted |
| [0018](0018-a-row-previews-the-subtree-no-other-row-shows.md) | Preview the subtree no other row shows | Accepted |
| [0019](0019-separate-logseq-semantics-from-todo-policy.md) | Separate Logseq semantics from Todo policy | Accepted |
