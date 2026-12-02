check:
    cargo fmt --all --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    cargo build --locked

# Delete the app's cache: per-graph SQLite indexes and nothing else. Derived from the Markdown
# graph, so the only cost is one rescan the next time a graph is opened. Keep this list in step
# with `src/paths.rs`.
clean-cache:
    rm -rf "$HOME/Library/Caches/com.xiaolutech.logseq-todo" "$HOME/.cache/logseq-todo"
