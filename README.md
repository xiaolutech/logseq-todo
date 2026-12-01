# Logseq Todo

A GPUI desktop task manager for Logseq Markdown graphs. Browse Today, Overdue,
Upcoming, or a Logseq status, and edit task metadata directly in the graph
through [logseq-graph](https://github.com/xiaolutech/logseq-graph).

On Apple silicon Macs, download the **Logseq Todo macOS** artifact from a
successful [CI run](https://github.com/xiaolutech/logseq-todo/actions/workflows/ci.yml).
Unzip the artifact, then unzip `Logseq Todo.zip`. Open **Logseq Todo.app**
and choose a graph folder. The preview is
ad-hoc signed, not notarized, so macOS may require approval in Privacy & Security.

From source: run `mise install`, then `mise exec -- cargo run -- /path/to/graph`.
You can omit the path to use the folder picker, or set `LOGSEQ_GRAPH`. On
Debian/Ubuntu, install `pkg-config libfontconfig1-dev libxkbcommon-dev
libxkbcommon-x11-dev libxcb1-dev libwayland-dev libvulkan1` and a Vulkan driver
(e.g. `mesa-vulkan-drivers`). The Linux picker needs a desktop portal.

Use `mise exec -- just check` to check the project. Repeating tasks can be
viewed and edited but can't be marked done in this version.
