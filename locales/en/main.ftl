app-name = Logseq Todo
open-task = Open task
edit-task = Edit task
expand-subtasks = Expand children
collapse-subtasks = Collapse children
language-name = English
today = Today
waiting-view = Waiting
overdue = Overdue
overdue-badge = { $count } overdue
upcoming = Upcoming
anytime = Anytime
someday = Someday
completed = Completed
calendar = Calendar
cards = Cards
settings-cards-hint = Review Logseq flashcards from this app.
cards-due = Due
cards-new = New
cards-all = All
cards-start = Start review
cards-back = Back to cards
cards-show-answer = Show answer · S
cards-forgotten = Forgotten
cards-hesitated = Took a while to recall
cards-remembered = Remembered
cards-tomorrow = Tomorrow
cards-no-preview = Schedule unavailable
cards-no-graph = Open a graph to see its flashcards.
cards-loading = Loading cards…
cards-no-due = No cards due.
cards-no-new = No new cards.
cards-empty = No flashcards. Mark a block with #card to add one.
cards-no-answer = This card has no answer blocks.
cards-done = Review complete
cards-reviewed = Cards reviewed: { $count }
cards-progress = Card { $progress }
cards-changed = This card changed. Return to the list to start a new review.
error-save-cards = Could not save the Cards setting: { $detail }
error-load-cards = Could not load flashcards: { $detail }
error-review-card = Could not save the review: { $detail }
calendar-month = Month
calendar-week = Week
calendar-previous-month = Previous month
calendar-next-month = Next month
calendar-previous-week = Previous week
calendar-next-week = Next week
calendar-week-day = { weekday-short-name } { $day }
calendar-week-month = { $start } – { $endDay }, { $year }
calendar-week-months = { $start } – { $end }, { $year }
calendar-week-years = { $start } – { $end }
calendar-empty-day = No dated tasks
calendar-close-day = Close day
calendar-more = +{ $count } more
working-group = In progress
due-soon-group = Due soon
today-group = Today
upcoming-range = Next { $days } days
no-graph = No graph
no-graph-title = No graph opened yet
shortcuts = Keyboard shortcuts
shortcuts-button = ?
shortcut-move = Move
shortcut-complete = Complete / reopen
shortcut-work = Start / pause
shortcut-edit = Edit
shortcut-status = Status menu (selected row)
shortcut-priority = Priority menu (selected row)
shortcut-scheduled = Scheduled date (selected row)
shortcut-deadline = Deadline (selected row)
with-key = { $label } ({ $key })
shortcut-view = Switch view
shortcut-search = Search tasks
shortcut-clear-search = Clear search
shortcut-toggle-pane = Toggle side pane
shortcut-focus-pane = Move focus between list and pane
settings = Settings
automatic-update-checks = Automatically check for updates
check-for-updates = Check for updates
update-checking = Checking for updates…
update-current = Logseq Todo is up to date.
update-check-failed = Could not check for updates. Please try again later.
update-available = Logseq Todo { $version } is available.
update-install = Download and install
update-release = Open release page
update-installing = Downloading and verifying the update…
update-install-failed = Could not install the update ({ $detail }). You can download it from the release page.
update-installed = The update is installed. Restart to use it.
update-finish-editing = The update is installed. Finish editing before restarting.
update-restart = Restart
update-restart-failed = Could not restart automatically. Quit and reopen Logseq Todo.
update-windows-ready = The update is ready to install.
update-windows-finish-editing = The update is ready. Finish editing before installing it.
update-windows-launch = Close app and install
update-windows-launch-failed = Could not launch the installer. Please try again.
update-windows-ready-short = Ready to install
update-windows-finish-editing-short = Finish editing to install
update-windows-launch-failed-short = Could not launch installer
update-checking-short = Checking…
update-current-short = Up to date
update-check-failed-short = Check failed
update-available-short = { $version } available
update-installing-short = Downloading and verifying…
update-install-failed-short = Install failed
update-installed-short = Update installed
update-restart-failed-short = Could not restart
update-check-again = Check again
update-retry = Retry
update-whats-new = What changed
update-dismiss = Dismiss update notice
error-save-updates = Could not save update settings: { $detail }
whats-new = What’s new in Logseq Todo { $version }
whats-new-dismiss = Got it
error-save-release-notes = Could not save release notes preference: { $detail }
release-notes = Release notes
view-release-notes = View release notes
release-notes-history = Version history
release-notes-current = Current version
release-notes-upcoming = Upcoming update
release-notes-empty = No release notes are available for this version.
density = Density
language = Language
theme = Theme
light = Light
dark = Dark
untitled-block = Untitled block
untitled-task = Untitled task
directive-query = Query
directive-export = Export
no-priority = None
tomorrow = Tomorrow
next-week = Next week
overdue-days = { $count ->
    [one] { $count } day overdue
   *[other] { $count } days overdue
    }
days-from-now = { $count ->
    [one] { $count } day from now
   *[other] { $count } days from now
    }
task-details = Task details
task-text = Task text
back-to-list = Back to list
open-full-page = Open full page
open-in-pane = Open in side pane
resize-pane = Resize side pane
resize-pane-hint = Use Left and Right arrows to resize, or double-click to reset.
page = Page
progress = Progress
add-property = + Property
add-block = Add a block
save = Save
cancel = Cancel
status = Status
priority = Priority
scheduled = Scheduled
deadline = Deadline
scheduled-short = Planned
deadline-short = Due
journal-short = Journal
view-date-tooltip = Shown in { $view } because of the { $kind ->
    [scheduled] scheduled date
    [deadline] deadline
   *[journal] journal date
    } ({ $date })
scheduled-label = SCHEDULED
deadline-label = DEADLINE
written = Written here
clear-date = Clear
pick-date = Pick date…
no-date = No date
repeat = Repeat
no-repeat = None
repeat-needs-date = Pick a planned or due date first
repeat-every = How often
repeat-cadence = When completed
repeat-cadence-once = Push the date on
repeat-cadence-once-hint = one step from the planned day, whatever day you finish
repeat-cadence-if-due = Only when due
repeat-cadence-if-due-hint = finishing early leaves the date alone
repeat-cadence-until = Skip to the next
repeat-cadence-until-hint = every missed occurrence is skipped
repeat-count = Count
repeat-unit = Unit
repeat-preview = Next { $date }
repeat-custom = Custom…
repeat-remove = No repeat
repeat-hourly = Hourly
repeat-daily = Daily
repeat-weekly = Weekly
repeat-monthly = Monthly
repeat-yearly = Yearly
repeat-hour = every { $count } hours
repeat-day = every { $count } days
repeat-week = every { $count } weeks
repeat-month = every { $count } months
repeat-year = every { $count } years
repeat-tooltip = Repeats { $rhythm } · { $spelling }
repeat-advanced = { $title } moved to { $date }
repeat-unit-hour = Hours
repeat-unit-day = Days
repeat-unit-week = Weeks
repeat-unit-month = Months
repeat-unit-year = Years
source = Logseq source
open-in-logseq = Open in Logseq
block-number = Block #{ $count }
more-bullets = { $count ->
    [one] { $count } more sub-bullet
   *[other] { $count } more sub-bullets
    }
opening-graph-title = Reading the graph…
opening-graph-hint = Pages are scanned in the background; tasks appear as soon as the first pass is done.
open-graph-hint = Open a Logseq Markdown graph to see its tasks.
no-tasks = No tasks in this view.
search-placeholder = Filter { $view }…
close-details = Close details
no-filter-matches = No tasks in this view match your filters.
empty-today = Nothing on your list today
empty-today-hint = Overdue tasks, tasks in progress, and tasks dated soon appear here.
open-graph = Open graph
open-graph-action = Open graph…
completed-group = Completed
recent-activity = Recent activity
unknown-time = Time unknown
task-updated = Task updated
task-completed = Task completed
undo = Undo
refresh = ↻ Refresh
comfortable = Comfortable
compact = Compact
error-load-activity = Could not load local task activity: { $detail }
error-open-graph = Could not open graph: { $detail }
error-open-logseq = Could not open the task in Logseq: { $detail }
error-folder-picker = Could not open the folder picker. You can pass the graph folder on the command line: { $detail }
error-record-activity = Task saved, but activity could not be recorded: { $detail }
error-refresh = Could not refresh tasks: { $detail }
skipped-pages = Could not read these files. Their tasks are not shown: { $files }
error-watch-graph = Could not watch graph files. External changes from Logseq will not load automatically until the watcher is reconnected: { $detail }
error-save-language = Could not save language preference: { $detail }
error-save-theme = Could not save theme preference: { $detail }
error-save-density = Could not save density preference: { $detail }
error-save-last-graph = Could not remember this graph for next time: { $detail }
error-startup = Cannot open Logseq Todo: { $detail }
error-edit-task = Could not edit task; nothing was changed, so you can retry: { $detail }
error-edit-permission-denied = The edit was not saved. Check the page’s permissions and encryption settings before trying again: { $detail }
error-edit-written = The edit is already on disk, but the task list could not be reloaded: { $detail }. Do not retype it; use Refresh to re-read it.
error-write-overwritten = Another writer changed the page before this change could be confirmed. Refresh to see the current page before trying again: { $detail }
error-write-recovery = The task edit reached disk, but the page may have changed at the same time. The previous version is available at { $path }.
error-write-recovery-sync = The task edit reached disk, but the page may have changed at the same time and the recovery file could not be confirmed durable. Check the recovery file at { $path }.
error-write-recovery-interrupted = Could not finish replacing the page. The previous version is available at { $path }.
error-invalid-title = Enter non-empty task text.
error-stale-task = This task changed in Logseq. Your unsaved text is kept as a draft.
copy-draft = Copy unsaved draft
error-task-metadata = Change priority or dates with the dedicated controls, not in task text.
error-repeat-needs-date = Give the task a date before making it repeat.

task-count = { $count ->
    [one] { $count } task
   *[other] { $count } tasks
    }
date-heading = { weekday-name }, { month-long-name } { $day }
date-short = { month-short-name } { $day }
date-full = { date-short }, { $year }
date-month = { month-long-name } { $year }
weekday-short-name = { $weekday ->
     [1] Mon
     [2] Tue
     [3] Wed
     [4] Thu
     [5] Fri
     [6] Sat
    *[7] Sun
    }
journal-date = Journal / { date-full }
weekday-name = { $weekday ->
     [1] Monday
     [2] Tuesday
     [3] Wednesday
     [4] Thursday
     [5] Friday
     [6] Saturday
    *[7] Sunday
    }
month-long-name = { $month ->
     [1] January
     [2] February
     [3] March
     [4] April
     [5] May
     [6] June
     [7] July
     [8] August
     [9] September
     [10] October
     [11] November
    *[12] December
    }
month-short-name = { $month ->
     [1] Jan
     [2] Feb
     [3] Mar
     [4] Apr
     [5] May
     [6] Jun
     [7] Jul
     [8] Aug
     [9] Sep
     [10] Oct
     [11] Nov
    *[12] Dec
    }

# Settings window
settings-open = Settings…
settings-subtitle = Everything the app remembers between launches.
settings-appearance = Appearance
settings-theme = Theme
settings-theme-light = Light
settings-theme-dark = Dark
settings-theme-system = Follow system
settings-density = Density
settings-language = Language
settings-pane-width = Side pane width
settings-pane-width-hint = Drag the divider beside a task, or reset it to the default width.
settings-pane-width-value = Default
settings-pane-width-reset = Reset
settings-views = View ranges
settings-workflow = Workflow
settings-workflow-todo = TODO / DOING
settings-workflow-now = LATER / NOW
settings-workflow-hint = Stored as :preferred-workflow in the current graph’s config.edn.
settings-show-waiting = Show WAITING
settings-show-waiting-hint = Add WAITING to status menus and show the Waiting view below Today.
settings-workflow-no-graph = Open a graph to change its workflow.
error-save-workflow = Could not save the graph workflow: { $detail }
error-read-workflow = Could not read the graph workflow: { $detail }
settings-due-soon = Today looks ahead
settings-due-soon-hint = Tasks dated within the next { $days } days also appear in Today.
settings-upcoming = Upcoming covers
settings-upcoming-hint = Upcoming shows the next { $days } days; later work joins Someday.
settings-days-unit = days
settings-updates = Updates
settings-updates-hint = Look at GitHub Releases when the app starts.
settings-graph = Graph
settings-graph-none = None chosen
settings-graph-startup = Opens at startup
settings-graph-follow = Follows the last graph opened
settings-graph-pinned = Pinned
settings-graph-pin = Use at startup
settings-graph-unpin = Stop using at startup
settings-graph-current = Current { $path }
settings-graph-rescan = Rescan
settings-mcp = MCP server
settings-mcp-enabled = Enabled
settings-mcp-hint = Listens only on this computer.
settings-advanced = Advanced
settings-mcp-port = Port
settings-mcp-port-hint = Empty uses port 41234; 0 asks for a free one. A change applies at once.
settings-mcp-port-invalid = Enter a port between 0 and 65535, or leave empty for the default.
settings-mcp-token = Token
settings-mcp-token-hint = Minted once on first run. A change applies at once.
settings-mcp-token-invalid = Token cannot contain spaces or control characters.
settings-mcp-show-token = Show token
settings-mcp-hide-token = Hide token
settings-mcp-current = Currently listening on
settings-mcp-command = Client command
settings-mcp-command-hint = Relays stdio to the running app.
settings-mcp-arguments = Client arguments
mcp-port-placeholder = Default port
mcp-token-placeholder = Generated each launch
mcp-not-listening = Not listening
settings-telemetry = Diagnostics
settings-telemetry-enabled = Send diagnostics automatically
settings-telemetry-hint = Sends diagnostic events to Sentry when a refresh, reconnect or failure needs explaining. Task text, titles and properties are never sent, and paths are redacted.
settings-telemetry-upload = Send diagnostics now
settings-telemetry-upload-hint = Uploads the current local diagnostic trail even when automatic sending is off.
settings-telemetry-upload-button = Upload
settings-telemetry-sending = Sending…
settings-telemetry-sent = Diagnostics sent.
settings-telemetry-failed = Could not send diagnostics: { $detail }
settings-about = About

about-title = About Logseq Todo
about-version = Version { $version }
about-graph = Graph
services = Services
quit-app = Quit { $name }
settings-on = On
settings-off = Off
error-save-settings = Could not save settings: { $detail }
error-mcp-listen = Could not start the MCP server: { $detail }

draft-current-title = Logseq now has: { $title }
open-draft-task = Open the conflicting task
dismiss-draft = Dismiss draft
draft-held = Unsaved text from a task changed in Logseq is kept here until you copy or dismiss it.
draft-held-of = Showing draft { $shown }.
move-draft = Next draft
move-draft-hint = Show the other held draft.
draft-kept-without-saving = This title holds your draft. Save with Cmd/Ctrl+Enter, or Esc to leave it here.
watch-reconnect = Refresh & Reconnect
shortcut-focus-search = Focus search
# Shown above a card whose page changed outside the app, once the card is back at its prompt to be read from the page as it is now.
cards-reread = This page changed outside the app. Read the card again before grading it.

# Shown after a grade when a card left the review without one: its page was edited, or it was
# graded somewhere else.
cards-gone = A card changed or was removed outside the app and left the review.
