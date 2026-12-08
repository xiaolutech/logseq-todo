# Changelog

Notable changes to Logseq Todo are listed here, newest version first.

## [Unreleased]

### Added

- Install updates from inside the Windows app when an installer is available.
- Read release notes before installing an update and see what's new after upgrading.

## [0.8.0] - 2026-12-07

### Added

- See how often a task repeats and set, change, or clear its repeater in the task detail page.

## [0.7.3] - 2026-12-05

### Changed

- Deadlines are colored by urgency. Hover over a deadline to see how soon it is due.
- Completed tasks now have their own section, and the app's header and sidebar share a consistent design.

### Fixed

- The sidebar starts at the top of the page on Windows.

## [0.7.2] - 2026-12-05

### Fixed

- Tasks without a priority show an empty priority slot even when you aren't hovering over them.

## [0.7.1] - 2026-12-05

### Changed

- The priority picker is more compact and can be opened directly from an empty priority slot.
- The task detail outline now uses the same bullet styling as the task list.

## [0.7.0] - 2026-12-05

### Added

- Task titles and notes render inline Markdown.
- MCP clients can create a task under a named section of a page.

### Changed

- Task lists group each page in a card and show metadata beneath the title.
- The task detail page has a fixed header and compact controls for task fields.

## [0.6.1] - 2026-12-04

### Fixed

- The sidebar brand shows the app icon again.
- A stale MCP endpoint file no longer routes clients around the running app.

## [0.6.0] - 2026-12-04

### Changed

- MCP clients can claim and release tasks for coordinated work.

### Removed

- MCP tools for editing and deleting existing note bullets were withdrawn.

### Fixed

- The task list no longer shifts down to show a loading line on every edit.

## [0.5.1] - 2026-12-04

### Added

- Use the MCP tools without opening the app via the standalone stdio server. Platform wheels are available on PyPI.
- MCP clients can read, edit, and delete existing note bullets.

### Fixed

- MCP status changes reject stale reads, and note writes better preserve multiline content.

## [0.4.0] - 2026-12-03

### Added

- Open a dedicated Settings window and start, pause, or configure the MCP server without restarting.
- MCP clients can create and complete tasks.
- The sidebar shows the installed version.

## [0.3.0] - 2026-12-03

### Added

- Open a full-width task detail page with an outline of notes and subtasks.
- Expand and collapse subtasks in lists without changing Logseq's saved fold state.
- Connect a local MCP client to read tasks and append progress notes.

### Changed

- Today focuses on the day's work and includes in-progress tasks.
- Theme and density choices are remembered across restarts.

## [0.2.0] - 2026-12-02

### Added

- Browse dated tasks in month and week calendars. Undated tasks from journal pages use the journal date.

### Changed

- Task and calendar views share a notebook-style layout.

## [0.1.2] - 2026-12-02

### Added

- A Windows installer is available alongside the macOS app.
- Check for updates automatically and install them in-app on supported macOS setups.
- Reopen the last graph at startup and see nested bullets under task rows.

### Changed

- The app has a new icon and refined task detail and filter controls.

## [0.1.1] - 2026-12-01

### Fixed

- Restore text rendering in the macOS app.

## [0.1.0] - 2026-12-02

### Added

- Search tasks, filter by tag, and jump from a task to its source block in Logseq.

### Fixed

- Open unindexed graphs faster and refresh date-based views at midnight.

## [0.0.1] - 2026-12-01

### Added

- First macOS release for file-based Logseq graphs: browse tasks by planning horizon or status, edit them in the app, and see changes made in Logseq.
- The interface is available in English and Simplified Chinese.
