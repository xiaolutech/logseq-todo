check:
    cargo fmt --all --check
    cargo clippy --locked --all-targets --features mcp-dev -- -D warnings
    cargo test --locked --features mcp-dev
    cargo build --locked

# Delete the app's cache: per-graph SQLite indexes and nothing else. Derived from the Markdown
# graph, so the only cost is one rescan the next time a graph is opened. The name comes from
# `packaging/identifier`, the same file `src/paths.rs` reads; Windows keeps its own name and has no
# recipe here because a Windows developer has `%LOCALAPPDATA%` in Explorer.
clean-cache:
    rm -rf "$HOME/Library/Caches/$(cat {{justfile_directory()}}/packaging/identifier)" "$HOME/.cache/$(cat {{justfile_directory()}}/packaging/identifier)"

mcp-build:
    ./script/mcp-build

# Build, install into /Applications and reopen the app.
[macos]
install:
    ./script/install-mac

# Run the working tree without packaging it: `just run [graph]`.
run *args:
    mise exec -- cargo run --release -- {{args}}
