# Logseq Todo

A GPUI desktop task manager for Logseq **Markdown** graphs. (DB graphs are not supported.)

![Logseq Todo](docs/screenshot.png)

## Features

- Views: Today, Overdue, Upcoming, Anytime, Someday, plus by status
- Edit a task's text, status, priority, scheduled date, and deadline in a detail pane
- Keyboard shortcuts for navigation, completion, start/pause, and editing
- Follows your system language (English, 简体中文); pick one in Settings or set `LOGSEQ_TODO_LANGUAGE`

## Download

On Apple silicon Macs, download the **Logseq Todo macOS** artifact from a successful
[CI run](https://github.com/xiaolutech/logseq-todo/actions/workflows/ci.yml),
unzip it, then unzip `Logseq Todo.zip`. Ordinary `main` builds are Developer ID
signed but not notarized; `v*` tag builds are signed and notarized.

## Build from source

```sh
mise install
mise exec -- cargo run -- /path/to/graph
```

Omit the path to use the folder picker, or set `LOGSEQ_GRAPH`. On Debian/Ubuntu,
install `pkg-config libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev
libxcb1-dev libwayland-dev libvulkan1` and a Vulkan driver (e.g.
`mesa-vulkan-drivers`); the Linux picker needs a desktop portal.

## Development

```sh
mise exec -- just check
```

See [AGENTS.md](AGENTS.md) and [docs/adr/](docs/adr/) for architecture decisions.
