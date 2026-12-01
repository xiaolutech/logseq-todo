# Logseq Todo

A GPUI desktop task manager for Logseq Markdown graphs. Click a task or press `e` to open its detail pane
and edit text, status, priority, scheduled date, or deadline. Text saves on
blur or Cmd/Ctrl+Enter; Esc closes the pane. Use the circle or `x` to complete
tasks. Click the status pill to start or pause; use the detail pane to choose
`CANCELED` or another status. Edits are saved through
[logseq-graph](https://github.com/xiaolutech/logseq-graph).
Logseq DB graphs aren't supported. Create tasks and subtasks in Logseq itself.
Completed and canceled tasks are sorted by activity recorded on this device;
tasks without a local record appear under Time unknown.

Today starts with work in progress (`DOING` and `NOW`), then includes tasks
planned for today, overdue, or due in the next three days. An undated `TODO`
or `LATER` goes in Anytime; set **Scheduled → Today** to bring it into Today.
Upcoming groups the next 14 days by date, and Someday groups later work by
month. Both use the earlier of the scheduled date and deadline. The Settings
menu holds density and Refresh; the top-right button switches the theme.

On Apple silicon Macs, download the **Logseq Todo macOS** artifact from a
successful [CI run](https://github.com/xiaolutech/logseq-todo/actions/workflows/ci.yml).
Unzip the artifact, then unzip `Logseq Todo.zip`. Open **Logseq Todo.app**
and choose a graph folder. For an artifact that is both signed and notarized,
use a `v*` tag build or a manual run with notarization enabled. Ordinary
`main` builds are Developer ID signed but not notarized. An artifact built
without the signing secrets, such as one from a fork, is ad-hoc signed.

From source: run `mise install`, then `mise exec -- cargo run -- /path/to/graph`.
You can omit the path to use the folder picker, or set `LOGSEQ_GRAPH`. On
Debian/Ubuntu, install `pkg-config libfontconfig1-dev libxkbcommon-dev
libxkbcommon-x11-dev libxcb1-dev libwayland-dev libvulkan1` and a Vulkan driver
(e.g. `mesa-vulkan-drivers`). The Linux picker needs a desktop portal.

The app follows your system language when supported and otherwise uses English.
Choose a language in **Settings** to save your choice, or set
`LOGSEQ_TODO_LANGUAGE=zh-CN` or `LOGSEQ_TODO_LANGUAGE=en` to override it at launch.
To add a language, add `locales/<language-tag>/main.ftl` with the same Fluent
message IDs as the English catalog. The app discovers it automatically at build time.
Status markers such as `TODO` and `DOING` are not translated. Only statuses
with tasks appear in the sidebar; all statuses remain available when changing
a task's status.

The checkbox and `x` complete tasks directly. Unchecking `DONE` reopens it as
`LATER` if the graph sets `:preferred-workflow :now`, or `TODO` otherwise.
Use `w` to start or pause work (`TODO` ↔ `DOING`, `LATER` ↔ `NOW`).
Logseq's time-tracking settings control ordinary clock entries. Completing a
repeating task logs the occurrence and advances the repeating planning dates
instead of moving the task to `DONE`.
Rows that leave a view briefly stay in place before collapsing. Completed
tasks are available in the collapsed Completed section of date views and of
the status view where they were completed. The Undo button briefly lets you
revert a status change, including a repeating completion.

Use `mise exec -- just check` to check the project.
