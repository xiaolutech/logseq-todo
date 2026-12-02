# Repository map

Architecture rules live in the [ADRs](docs/adr/README.md). Use mise and run
`mise exec -- just check` locally; CI runs the same recipe. The prek hooks are
configured in `prek.toml`.

| Location | Contents |
| --- | --- |
| `README.md` | Product scope and how to run the app |
| `docs/adr/` | Accepted architecture decisions |
| `script/` | Executable scripts run from the repository root; the Release workflow uses `bundle-mac` to build, sign and zip the macOS app and `bundle-windows` to build the Inno Setup installer |
| `packaging/` | App bundle metadata, the icon source and the signing and notarization guide |
| `src/tasks/` | Task model, task store and graph IO, view predicates and edit types, behind one facade |
| `src/presentation.rs` | View policy: grouping, ordering and completion rules |
| `src/ui/` | GPUI shell, command queue/session, editor, motion, activity and watch; `appearance/` composes pages, `components/` holds task/calendar/navigation views, and theme/widgets are shared |
| `src/locale.rs` | Localization |
| `fixtures/` | Synthetic Markdown graphs for tests and demos |
