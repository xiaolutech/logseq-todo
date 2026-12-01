# Logseq Todo

A GPUI desktop task manager for Logseq Markdown graphs. Browse Today, Overdue,
Upcoming, or a Logseq status. Click a task or press `e` to open its detail pane
and edit text, status, priority, scheduled date, or deadline. Text saves on
blur or Cmd/Ctrl+Enter; Esc closes the pane. Use the circle or `x` to complete
tasks, or choose another status from the row's status menu. Edits are saved through
[logseq-graph](https://github.com/xiaolutech/logseq-graph).
Logseq DB graphs aren't supported. Create tasks and subtasks in Logseq itself.
Completed and canceled tasks are sorted by activity recorded on this device;
tasks without a local record appear under Time unknown.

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

The app follows your system language (English or Simplified Chinese; other
languages fall back to English). Use the **语言：简体中文** / **Language: English**
button in the sidebar to switch and save your choice, or set
`LOGSEQ_TODO_LANGUAGE=zh-CN` or `LOGSEQ_TODO_LANGUAGE=en` to override it at launch.
Status markers such as `TODO` and `DOING` are not translated. Only statuses
with tasks appear in the sidebar; all statuses remain available when changing
a task's status.

Use `mise exec -- just check` to check the project. Repeating tasks can be
viewed and edited but can't be marked done in this version.
