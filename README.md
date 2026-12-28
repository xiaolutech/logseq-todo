# <img src="packaging/icon.svg" width="40" align="middle" alt=""> Logseq Todo

A GPUI desktop task manager for Logseq **Markdown** graphs. (DB graphs are out of scope: this is a
companion to the Markdown workflow.)

## Features

- Sidebar: Today (including overdue work), Upcoming, Anytime, Someday, and Completed; Calendar and Cards are in the footer
- How far each view looks ahead is a setting: Today takes its own day plus a few ahead, Upcoming
  takes the next stretch, and later work belongs to Someday
- A task written in a journal page is dated by that page, and the calendar keeps that day next to the day it is planned or due
- A task's nested bullets appear indented beneath its title in the list, including a sub-task this
  view has no row of its own for
- Edit a task's text, status, priority, scheduled date, and deadline in a detail pane
- A repeating task shows how often it repeats, and the detail pane sets, changes or clears that
  rhythm; completing it moves the date on and leaves the next occurrence where Logseq expects it
- Open a task's source block in Logseq from its detail pane or with `o` in the task list; this may add an `id::` property to the block
- Keyboard shortcuts for navigation, completion, start/pause, editing, and a selected row's status, priority, scheduled date and deadline
- Right-click a task row for the same actions, with its current status, priority and dates checked
- Follows your system language (English, 简体中文); pick one in Settings or set `LOGSEQ_TODO_LANGUAGE`

## Download

Download from [Releases](https://github.com/xiaolutech/logseq-todo/releases) or see what changed in the [changelog](CHANGELOG.md).

| System | File | Install |
| --- | --- | --- |
| macOS (Apple silicon) | `Logseq-Todo-vX.Y.Z-macos-aarch64.zip` | Unzip it, then move `Logseq Todo.app` to Applications |
| Windows (x64) | `Logseq-Todo-vX.Y.Z-windows-x86_64-setup.exe` | Run the installer; it installs for the current user and needs no administrator rights |

The [nightly prerelease](https://github.com/xiaolutech/logseq-todo/releases?q=nightly&expanded=true) contains
development builds for both platforms and is not offered by the auto-updater. Both the release and
nightly macOS builds are Developer ID signed and notarized. The Windows installer is not code-signed
yet, so SmartScreen warns before it runs.

The in-app updater trusts only a Developer ID download and replaces the bundle only when it could
identify the running one. A local `script/install-mac` build is signed ad-hoc, so it offers the
release page instead of "Download and install"; install a Developer ID release once to get in-app
updates back.

## MCP

The MCP tools — list, search, inspect, and write progress on tasks — run over stdio, with or
without the app:

```sh
uvx logseq-todo --mcp-serve --graph ~/path/to/graph
```

Without `--graph` it uses `LOGSEQ_GRAPH`, the default graph in the settings, or the graph the app
opened last. If the app is running it relays to the app, so there is one writer; a graph named on
the command line is served by the process itself. See [ADR-0014](docs/adr/0014-serve-mcp-over-stdio.md)
for the rules.

## Build from source

```sh
mise install
mise exec -- cargo run -- /path/to/graph
```

Omit the path to reopen the last graph or use the folder picker, or set `LOGSEQ_GRAPH`. On Debian/Ubuntu,
install `pkg-config libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev
libxcb1-dev libwayland-dev libvulkan1` and a Vulkan driver (e.g.
`mesa-vulkan-drivers`); the Linux picker needs a desktop portal. `script/bundle-windows` wraps the
release binary in the installer, and needs the Inno Setup 6 compiler.

## Development

```sh
mise exec -- just check
```

Build, install into `/Applications` and reopen the app (replaces the running copy):

```sh
just install
```

Or run the working tree without packaging it: `just run [graph]`.

See [AGENTS.md](AGENTS.md) and [docs/adr/](docs/adr/) for architecture decisions.
