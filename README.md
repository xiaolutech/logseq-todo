# Logseq Todo

A GPUI desktop task manager for Logseq **Markdown** graphs. (DB graphs are not supported.)

![Logseq Todo](docs/screenshot.png)

## Features

- Views: Today, Overdue, Upcoming, Anytime, Someday, plus by status
- A task's nested bullets appear indented beneath its title in the list
- Edit a task's text, status, priority, scheduled date, and deadline in a detail pane
- Open a task's source block in Logseq from its detail pane or with `o` in the task list; this may add an `id::` property to the block
- Keyboard shortcuts for navigation, completion, start/pause, and editing
- Follows your system language (English, 简体中文); pick one in Settings or set `LOGSEQ_TODO_LANGUAGE`

## Download

On Apple silicon Macs, download `Logseq-Todo-vX.Y.Z-macos-aarch64.zip` from
[Releases](https://github.com/xiaolutech/logseq-todo/releases), unzip it, then move
`Logseq Todo.app` to Applications. Releases are Developer ID signed and notarized;
ordinary `main` CI builds are signed but not notarized.

## Build from source

```sh
mise install
mise exec -- cargo run -- /path/to/graph
```

Omit the path to reopen the last graph or use the folder picker, or set `LOGSEQ_GRAPH`. On Debian/Ubuntu,
install `pkg-config libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev
libxcb1-dev libwayland-dev libvulkan1` and a Vulkan driver (e.g.
`mesa-vulkan-drivers`); the Linux picker needs a desktop portal.

## Development

```sh
mise exec -- just check
```

See [AGENTS.md](AGENTS.md) and [docs/adr/](docs/adr/) for architecture decisions.
