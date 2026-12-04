# logseq-todo-mcp

The Logseq Todo MCP tools over stdio: one command, no window, and no running app to keep in the
background. It is the app's own executable started as `--mcp-serve`, not a second implementation of
the tools.

```sh
npx logseq-todo-mcp --graph ~/path/to/graph
```

`--graph` is optional. Without it the server uses `LOGSEQ_GRAPH`, then the default graph in the app
settings, then the graph the app opened last.

## What it does on first run

The package carries no binary. On first use it downloads the macOS release for the package version
(`Logseq-Todo-vX.Y.Z-macos-aarch64.zip`), takes the executable out of the app bundle and caches it
under `~/.cache/logseq-todo-mcp/<version>/`. Later runs start the cached file.

| Variable | Effect |
| --- | --- |
| `LOGSEQ_TODO_BIN` | Start that executable instead of downloading or using the cache |
| `XDG_CACHE_HOME` | Where the downloaded executable is kept |

Only Apple silicon macOS is published as an archive. On Windows the release is an installer, and
Linux builds do not ship, so both need `LOGSEQ_TODO_BIN` after installing or building by hand.

## Two states, one command

- The app is closed: the process serves the tools itself.
- The app is running: the process relays to the app, so there is still one writer.

The second case prints `relaying to it` on stderr. The graph write lock serialises writes either
way, but a server that started before the app and then answered locally would be a second writer, so
close one before starting the other.

## Client configuration

```json
{
  "mcpServers": {
    "logseq-todo": {
      "command": "npx",
      "args": ["-y", "logseq-todo-mcp", "--graph", "/path/to/graph"]
    }
  }
}
```

`package.json`'s `version` must equal `Cargo.toml`'s, because it is the release tag the download
uses.
