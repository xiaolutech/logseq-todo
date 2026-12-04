# Architecture decisions

ADRs record settled architectural decisions, one cohesive decision per file.
Use the title, status, date, context, decision, and consequences format below.

An ADR carries the ground a decision stands on, nothing else: what was rejected, what cost is
accepted. Facts the code or its tests own — tool lists, property names, defaults — are named by path
(`docs/mcp-design.md`, `src/`), never copied here; a copy cannot fail a build, so it drifts.

| ADR | Decision | Status |
| --- | --- | --- |
| [0001](0001-markdown-graphs-only.md) | Support file-based Markdown graphs only | Accepted |
| [0002](0002-embed-logseq-graph.md) | Embed logseq-graph for all graph access | Accepted |
| [0003](0003-limit-task-writes.md) | Limit writes to existing task status and content | Accepted |
| [0004](0004-keep-graph-logic-out-of-gpui.md) | Keep graph logic out of GPUI | Accepted |
| [0005](0005-route-graph-work-through-a-command-queue.md) | Route graph work through a command queue | Accepted |
| [0006](0006-identify-tasks-by-a-stable-id.md) | Identify tasks by a stable id | Accepted |
| [0007](0007-update-from-github-releases.md) | Update from GitHub Releases | Accepted |
| [0009](0009-build-a-component-based-ui.md) | Build a component-based UI | Accepted |
| [0010](0010-date-a-task-by-its-journal-page.md) | Date a task by its journal page | Accepted |
| [0011](0011-separate-list-disclosure-from-graph-folding.md) | Separate list disclosure from graph folding | Accepted |
| [0012](0012-mcp-in-the-gui-client.md) | Embed an MCP server in the GUI client | Accepted |
| [0013](0013-mcp-dev-server.md) | Serve MCP headlessly for development | Accepted |
| [0014](0014-serve-mcp-over-stdio.md) | Serve MCP over stdio without the app | Accepted |
| [0015](0015-machine-state-lives-beside-the-graph.md) | Keep machine-local coordination state beside the graph | Accepted |
| [0016](0016-no-property-of-its-own.md) | Write no property of the app's own | Accepted |
