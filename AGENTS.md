# Repository map

Architecture rules live in the [ADRs](docs/adr/README.md). Use mise and run
`mise exec -- just check` locally; CI runs the same recipe. The prek hooks are
configured in `prek.toml`.

| Location | Contents |
| --- | --- |
| `README.md` | Product scope and how to run the app |
| `docs/adr/` | Accepted architecture decisions |
| `src/tasks.rs` | Task model, graph queries and writes |
| `src/ui.rs`, `src/locale.rs` | GPUI interface and localization |
| `fixtures/` | Synthetic Markdown graphs for tests and demos |
