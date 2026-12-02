# Repository map

Architecture rules live in the [ADRs](docs/adr/README.md). Use mise and run
`mise exec -- just check` locally; CI runs the same recipe. The prek hooks are
configured in `prek.toml`.

| Location | Contents |
| --- | --- |
| `README.md` | Product scope and how to run the app |
| `docs/adr/` | Accepted architecture decisions |
| `script/` | Executable scripts run from the repository root; `bundle-mac` builds, signs and zips the macOS app and is what the Release workflow runs; `bundle-windows` builds the Inno Setup installer that CI uploads and a release publishes |
| `packaging/` | App bundle metadata, the icon source and the signing and notarization guide |
| `src/tasks/` | Task model, task store and graph IO, view predicates and edit types, behind one facade |
| `src/presentation.rs` | View policy: grouping, ordering and completion rules |
| `src/ui/` | GPUI shell and its submodules: command queue and session, editor, motion, `appearance/*`, activity, watch |
| `src/locale.rs` | Localization |
| `fixtures/` | Synthetic Markdown graphs for tests and demos |
