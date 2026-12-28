//! The app shell: the window, the graphs it can open and the keyboard that drives it.

mod activity;
mod appearance;
mod cards;
mod command;
mod components;
mod day;
mod editor;
mod events;
mod filter;
mod mcp_endpoint;
mod motion;
mod outliner;
mod session;
mod theme;
mod updates;
mod view;
mod view_actions;
mod watch;
mod widgets;
mod workflow;

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

use chrono::{DateTime, Local, NaiveDate};
use gpui::{
    App, Context, Entity, FocusHandle, KeyDownEvent, ListAlignment, ListOffset, ListState,
    PathPromptOptions, Window, px,
};
use gpui_component::input::{InputEvent, InputState};
use logseq_todo::config::{Config, Density, Theme};
use logseq_todo::mcp;
use logseq_todo::presentation::{CalendarMode, Group, work_status};
use logseq_todo::tasks::{Change, Horizon, Task, TaskId, TaskStore, View};

use crate::locale::Locale;
use activity::Activity;
use command::Command;
use components::task::{RowPicker, RowPickerOpen};
// Bound here rather than in each child, because `ui::appearance::*` reads them as `super::super::*`.
use editor::Editor;
use filter::Filters;
use motion::{StatusMotion, UndoStatus};
use session::Leave;

/// A page of the window that is not one of the task views.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Surface {
    #[cfg(any(test, target_os = "macos"))]
    About,
    Cards,
    Settings,
    ReleaseNotes,
}

pub struct TodoApp {
    locale: Locale,
    store: Option<TaskStore>,
    root: Option<PathBuf>,
    /// The graph being read, shown while its first listing is still in flight.
    opening: Option<PathBuf>,
    graph_generation: u64,
    workflow: workflow::Workflow,
    tasks: Vec<Task>,
    view: View,
    /// The page standing in for the task views, if any: pages replace the content, not the window.
    surface: Option<Surface>,
    /// A menu-initiated page navigation waiting for the next frame's window context.
    #[cfg(any(test, target_os = "macos"))]
    pending_surface: Option<Surface>,
    cards: cards::Cards,
    filters: Filters,
    today: NaiveDate,
    calendar_mode: CalendarMode,
    calendar_anchor: NaiveDate,
    calendar_popup: Option<NaiveDate>,
    clock: Box<dyn Fn() -> DateTime<Local>>,
    _day_timer: gpui::Task<()>,
    _day_activation: gpui::Subscription,
    _mcp_endpoint_timer: gpui::Task<()>,
    _mcp_endpoint_activation: gpui::Subscription,
    _mcp: gpui::Task<()>,
    mcp_queue: async_channel::Sender<mcp::Envelope>,
    mcp_server: Option<mcp::Server>,
    pending: VecDeque<Command>,
    in_flight: bool,
    /// What the app does once the queue has drained and the open editor's draft has landed.
    leave: Option<Leave>,
    /// The graph to open on the next frame, after a leave's last write landed.
    open_graph_after_save: Option<PathBuf>,
    #[cfg(test)]
    quit_completed: bool,
    error: Option<String>,
    /// Why the file watcher is not running, if it failed to start. Kept apart from `error`: a
    /// manual refresh clears `error`, but only a newly installed watcher clears this.
    watch_failure: Option<String>,
    /// How a watcher is started for a graph root. A field so tests can make creation fail.
    watch: watch::Starter,
    editor: Option<Editor>,
    /// The open Zoom was sent to the full page from the side pane (or was opened below the pane
    /// breakpoint); closing it resets this so the next open uses the wide-window default again.
    zoom_full_page: bool,
    /// Keyboard focus for the side pane container, so F6 can move focus out of the list into it.
    pane_focus: FocusHandle,
    /// Keyboard focus for the divider between the list and the pane.
    pane_separator_focus: FocusHandle,
    /// The divider is being dragged, and whether this drag changed the width.
    pane_resizing: bool,
    pane_resize_dirty: bool,
    focus: FocusHandle,
    titlebar_pressed: bool,
    list: ListState,
    selected: Option<TaskId>,
    /// The row action picker opened from a shortcut or the row's context menu.
    row_picker: Option<(TaskId, RowPickerOpen)>,
    dark: bool,
    compact: bool,
    config: Config,
    config_file: Option<PathBuf>,
    /// The two text fields of the MCP section, kept alive with the view so their contents survive
    /// leaving the page.
    mcp_port: Entity<InputState>,
    mcp_token: Entity<InputState>,
    mcp_port_error: Option<(String, String)>,
    mcp_token_error: Option<(String, String)>,
    mcp_advanced_open: bool,
    /// The two day-count fields of the view section, kept alive with the view like the MCP fields.
    due_soon_days: Entity<InputState>,
    upcoming_days: Entity<InputState>,
    _mcp_port: gpui::Subscription,
    _mcp_token: gpui::Subscription,
    _due_soon_days: gpui::Subscription,
    _upcoming_days: gpui::Subscription,
    _appearance: gpui::Subscription,
    activity: Activity,
    motions: Vec<StatusMotion>,
    undo: Option<UndoStatus>,
    completed: Vec<(View, Task)>,
    list_expansion: HashMap<TaskId, bool>,
    entries: Vec<appearance::Entry>,
    watcher: Option<(watch::Watch, gpui::Task<()>)>,
    external_anchor: Option<(ListOffset, Option<(TaskId, bool)>)>,
    recovered_drafts: Vec<RecoveredDraft>,
    /// The next sequence number a queued edit is tagged with, so a completion can be traced
    /// back to the draft it resolved.
    next_edit: u64,
    /// The draft's task the notice is acting on while several are held.
    draft_shown: Option<TaskId>,
    skipped_pages: Vec<PathBuf>,
    sync_title: Option<PendingTitleSync>,
    open_after_save: Option<TaskId>,
    updates: updates::Updates,
    /// The last manual diagnostic upload's state, shown in Settings.
    telemetry_status: Option<TelemetryUpload>,
    /// Test stand-in for launching an installed update, so a restart test does not start a process.
    #[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
    update_restart: Option<UpdateRestartLaunch>,
}

/// How a test starts an installed update, in place of the real platform launch.
#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
type UpdateRestartLaunch = Box<dyn FnMut(Option<&std::path::Path>) -> anyhow::Result<()>>;

/// The state of the manual diagnostics upload offered in Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ui) enum TelemetryUpload {
    Sending,
    Sent,
    Failed(String),
}

struct PendingTitleSync {
    task: TaskId,
    field: String,
    persisted: String,
}

/// Unsaved task text kept back because its task changed elsewhere before the write could land.
///
/// The graph and task the text came from travel with it: the banner can reopen that task for a
/// comparison and a retry only while the same graph is open and the task still resolves, and
/// falls back to copying the text alone when either is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RecoveredDraft {
    graph: PathBuf,
    task: TaskId,
    text: String,
    /// The sequence number of the title write that was refused. The draft belongs to one write,
    /// so a later write for the same task — an inline edit that succeeded, a retry that failed —
    /// is never mistaken for it.
    edit: u64,
}

impl TodoApp {
    pub fn new(
        locale: Locale,
        config: Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_config(
            locale,
            Local::now,
            config,
            logseq_todo::paths::settings(),
            window,
            cx,
        )
    }

    #[cfg(test)]
    fn with_clock(
        locale: Locale,
        clock: impl Fn() -> DateTime<Local> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_config(locale, clock, Config::default(), None, window, cx)
    }

    fn with_config(
        locale: Locale,
        clock: impl Fn() -> DateTime<Local> + 'static,
        config: Config,
        config_file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        use gpui::AppContext as _;
        #[cfg(any(test, target_os = "macos"))]
        let menu_target = cx.entity().downgrade();
        #[cfg(any(test, target_os = "macos"))]
        cx.set_global(app_menu::MenuTarget(menu_target));
        let dark = config.theme.is_dark(system_dark(window));
        appearance::apply_theme(dark, window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let pane_focus = cx.focus_handle();
        let pane_separator_focus = cx.focus_handle();
        let (_day_timer, _day_activation) = day::observe(window, cx);
        let (_mcp_endpoint_timer, _mcp_endpoint_activation) = mcp_endpoint::observe(window, cx);
        let today = clock().date_naive();
        let (mcp_queue, mcp_incoming) = async_channel::unbounded::<mcp::Envelope>();
        let mcp_server = if cfg!(test) {
            None
        } else {
            match mcp::start(mcp_queue.clone(), &config.mcp) {
                Ok(server) => server,
                Err(error) => {
                    logseq_todo::telemetry::error(
                        "mcp-listen-failed",
                        "could not start the MCP server",
                        Some(&format!("{error:#}")),
                    );
                    eprintln!("MCP server could not start: {error}");
                    None
                }
            }
        };
        let _appearance = {
            let this = cx.entity().downgrade();
            window.observe_window_appearance(move |window, cx| {
                this.update(cx, |app, cx| app.sync_system_theme(window, cx))
                    .ok();
            })
        };
        {
            // A native close takes the same save-before-leave path as the menu's Quit: refuse the
            // close while a draft is unsaved and let the write finish and quit instead.
            let this = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_window, cx| {
                this.update(cx, |app, cx| app.should_close_window(cx))
                    .unwrap_or(true)
            });
        }
        let _mcp = cx.spawn(async move |this, cx| {
            while let Ok(envelope) = mcp_incoming.recv().await {
                this.update(cx, |app, cx| {
                    app.enqueue(
                        Command::Mcp {
                            request: envelope.request,
                            reply: envelope.reply,
                        },
                        cx,
                    );
                })
                .ok();
            }
        });
        let updates = updates::Updates::load(&config, config_file.is_some());
        let mcp_port = cx
            .new(|cx| InputState::new(window, cx).placeholder(locale.text("mcp-port-placeholder")));
        let mcp_token = cx.new(|cx| {
            InputState::new(window, cx).placeholder(locale.text("mcp-token-placeholder"))
        });
        let port_value = config
            .mcp
            .port
            .map(|port| port.to_string())
            .unwrap_or_default();
        let token_value = config.mcp.token.clone().unwrap_or_default();
        mcp_port.update(cx, |state, cx| state.set_value(port_value, window, cx));
        mcp_token.update(cx, |state, cx| {
            state.set_masked(true, window, cx);
            state.set_value(token_value, window, cx);
        });
        let _mcp_port = cx.subscribe(&mcp_port, |app, input, event, cx| match event {
            InputEvent::Change => {
                let value = input.read(cx).value();
                if app
                    .mcp_port_error
                    .as_ref()
                    .is_some_and(|(invalid, _)| invalid != value.as_ref())
                {
                    app.mcp_port_error = None;
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let value = input.read(cx).value().to_string();
                app.set_mcp_port(&value, cx);
            }
            _ => {}
        });
        let _mcp_token = cx.subscribe(&mcp_token, |app, input, event, cx| match event {
            InputEvent::Change => {
                let value = input.read(cx).value();
                if app
                    .mcp_token_error
                    .as_ref()
                    .is_some_and(|(invalid, _)| invalid != value.as_ref())
                {
                    app.mcp_token_error = None;
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let value = input.read(cx).value().to_string();
                app.set_mcp_token(&value, cx);
            }
            _ => {}
        });
        let due_soon_days = cx.new(|cx| InputState::new(window, cx));
        let upcoming_days = cx.new(|cx| InputState::new(window, cx));
        let horizon = config.horizon();
        due_soon_days.update(cx, |state, cx| {
            state.set_value(horizon.due_soon().to_string(), window, cx)
        });
        upcoming_days.update(cx, |state, cx| {
            state.set_value(horizon.upcoming().to_string(), window, cx)
        });
        let _due_soon_days = cx.subscribe(&due_soon_days, |app, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                app.set_due_soon_days(&value, cx);
            }
        });
        let _upcoming_days = cx.subscribe(&upcoming_days, |app, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                app.set_upcoming_days(&value, cx);
            }
        });
        let view = View::Today;
        Self {
            locale,
            store: None,
            root: None,
            opening: None,
            graph_generation: 0,
            workflow: workflow::Workflow::default(),
            tasks: Vec::new(),
            view,
            surface: None,
            #[cfg(any(test, target_os = "macos"))]
            pending_surface: None,
            cards: cards::Cards::default(),
            filters: Filters::new(locale, view, window, cx),
            today,
            calendar_mode: CalendarMode::Month,
            calendar_anchor: today,
            calendar_popup: None,
            clock: Box::new(clock),
            _day_timer,
            _day_activation,
            _mcp_endpoint_timer,
            _mcp_endpoint_activation,
            _mcp,
            mcp_queue,
            mcp_server,
            pending: VecDeque::new(),
            in_flight: false,
            leave: None,
            open_graph_after_save: None,
            #[cfg(test)]
            quit_completed: false,
            error: None,
            watch_failure: None,
            watch: watch::watch,
            editor: None,
            zoom_full_page: false,
            pane_focus,
            pane_separator_focus,
            pane_resizing: false,
            pane_resize_dirty: false,
            focus,
            titlebar_pressed: false,
            list: ListState::new(0, ListAlignment::Top, px(240.)),
            selected: None,
            row_picker: None,
            dark,
            compact: config.density == Density::Compact,
            config,
            config_file,
            mcp_port,
            mcp_token,
            mcp_port_error: None,
            mcp_token_error: None,
            mcp_advanced_open: false,
            due_soon_days,
            upcoming_days,
            _mcp_port,
            _mcp_token,
            _due_soon_days,
            _upcoming_days,
            _appearance,
            activity: Activity::default(),
            motions: Vec::new(),
            undo: None,
            completed: Vec::new(),
            list_expansion: HashMap::new(),
            entries: Vec::new(),
            watcher: None,
            external_anchor: None,
            recovered_drafts: Vec::new(),
            next_edit: 0,
            draft_shown: None,
            skipped_pages: Vec::new(),
            sync_title: None,
            open_after_save: None,
            updates,
            telemetry_status: None,
            #[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
            update_restart: None,
        }
    }

    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Switching away must not drop what the Zoom holds: write the current graph's draft
        // first and switch only once the write has landed (or stay put if it fails).
        if self.has_unsaved_work(cx) {
            self.request_leave(Leave::Open(path), cx);
            return;
        }
        self.graph_generation += 1;
        self.error = None;
        self.editor = None;
        self.zoom_full_page = false;
        self.open_after_save = None;
        self.selected = None;
        self.row_picker = None;
        self.list_expansion.clear();
        // Show the graph and its page before the read finishes, so choosing a folder never looks
        // like a dead end; the worker fills the rows in when it is done.
        self.opening = Some(path.clone());
        self.cards = cards::Cards::default();
        self.surface = None;
        #[cfg(any(test, target_os = "macos"))]
        {
            self.pending_surface = None;
        }
        self.view = View::Today;
        self.sync_search_placeholder(window, cx);
        self.calendar_popup = None;
        self.list.reset(0);
        self.enqueue(Command::Open(path), cx);
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_surface(Surface::Settings, window, cx);
    }

    /// A menu command arrives while the menu — not the window — holds the keyboard, so there is no
    /// window to hand. Queue the navigation so the next frame runs `show_surface` with a window.
    #[cfg(any(test, target_os = "macos"))]
    pub(super) fn open_page_from_menu(&mut self, surface: Surface, cx: &mut Context<Self>) {
        self.pending_surface = Some(surface);
        cx.notify();
    }

    /// Commit any open editor draft and wait for in-flight graph work before quitting.
    ///
    /// If saving fails or a conflicting draft is still held, the quit is cancelled so the draft
    /// remains on screen.
    #[cfg(any(test, target_os = "macos"))]
    pub(super) fn request_quit(&mut self, cx: &mut Context<Self>) {
        self.request_leave(Leave::Quit, cx);
    }

    pub(super) fn open_release_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_surface(Surface::ReleaseNotes, window, cx);
    }

    /// Bring a page up in this window.
    ///
    /// It is a surface of the view, not a second window: the rail, the titlebar and the theme stay
    /// the ones the person is already looking at, and leaving is one key or one click away.
    pub(super) fn show_surface(
        &mut self,
        surface: Surface,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_some() {
            self.close_editor(window, cx);
        }
        if surface == Surface::Settings {
            self.set_mcp_advanced_open(false, window, cx);
            self.sync_settings_fields(window, cx);
        }
        self.surface = Some(surface);
        self.row_picker = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.surface,
            Some(Surface::Settings | Surface::ReleaseNotes)
        ) {
            self.close_surface(window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    pub(super) fn close_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.surface.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    /// Read the saved MCP values into the page's fields, so it never shows a value the file has
    /// already moved past (another instance may have edited it).
    fn sync_settings_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let port = self
            .config
            .mcp
            .port
            .map(|port| port.to_string())
            .unwrap_or_default();
        let token = self.config.mcp.token.clone().unwrap_or_default();
        let horizon = self.horizon();
        self.mcp_port_error = None;
        self.mcp_token_error = None;
        self.mcp_port
            .update(cx, |state, cx| state.set_value(port, window, cx));
        self.mcp_token
            .update(cx, |state, cx| state.set_value(token, window, cx));
        self.due_soon_days.update(cx, |state, cx| {
            state.set_value(horizon.due_soon().to_string(), window, cx)
        });
        self.upcoming_days.update(cx, |state, cx| {
            state.set_value(horizon.upcoming().to_string(), window, cx)
        });
    }

    /// The windows the planning views read, kept in one place so every reader agrees.
    pub(super) fn horizon(&self) -> Horizon {
        self.config.horizon()
    }

    /// Escape leaves a page, even while one of its text fields has the keyboard: the release notes
    /// return to the settings they sit under.
    pub(super) fn surface_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.surface == Some(Surface::Cards) && self.card_key_down(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key != "escape" {
            return;
        }
        match self.surface {
            Some(Surface::ReleaseNotes) => {
                self.show_surface(Surface::Settings, window, cx);
                cx.stop_propagation();
            }
            // Escape leaves a review the way the Back button does, and Back is disabled while a
            // grade is on its way: leaving mid-save would let the callback pop the head of the
            // next review the reader starts.
            Some(Surface::Cards) if self.cards.in_review() => {
                self.leave_cards(window, cx);
            }
            Some(Surface::Settings | Surface::Cards) => {
                self.close_surface(window, cx);
                cx.stop_propagation();
            }
            #[cfg(any(test, target_os = "macos"))]
            Some(Surface::About) => {
                self.close_surface(window, cx);
                cx.stop_propagation();
            }
            None => {}
        }
    }

    pub(super) fn choose_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.locale.text("open-graph").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = picker.await;
            this.update_in(cx, |app, window, cx| match picked {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        app.open(path, window, cx);
                    }
                }
                Ok(Err(error)) => {
                    app.error = Some(app.locale.error("error-folder-picker", error));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn switch_language(
        &mut self,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.locale = locale;
        gpui_component::set_locale(self.locale.code());
        self.sync_search_placeholder(window, cx);
        let code = locale.code().to_owned();
        self.save_config(
            |config| config.language = Some(code.clone()),
            "error-save-language",
        );
        cx.notify();
    }

    /// Set the theme the window paints, following the system when the setting asks for it.
    pub(super) fn set_theme(&mut self, theme: Theme, window: &mut Window, cx: &mut Context<Self>) {
        self.save_config(|config| config.theme = theme, "error-save-theme");
        self.dark = theme.is_dark(system_dark(window));
        appearance::apply_theme(self.dark, window, cx);
        cx.notify();
    }

    pub(super) fn toggle_density(&mut self, cx: &mut Context<Self>) {
        self.set_density(
            if self.compact {
                Density::Comfortable
            } else {
                Density::Compact
            },
            cx,
        );
    }

    pub(super) fn set_density(&mut self, density: Density, cx: &mut Context<Self>) {
        self.save_config(|config| config.density = density, "error-save-density");
        self.compact = density == Density::Compact;
        cx.notify();
    }

    /// Apply one change to the settings in memory and on disk.
    ///
    /// The file is re-read and only this change is applied on top, so two instances editing
    /// different settings do not write each other's values back. A failed write leaves the change
    /// visible in this window and reports why, rather than silently reverting it.
    pub(super) fn save_config(&mut self, change: impl Fn(&mut Config), error_key: &str) {
        change(&mut self.config);
        let Some(file) = self.config_file.as_deref() else {
            return;
        };
        let mut on_disk = Config::load_from(file);
        change(&mut on_disk);
        if let Err(error) = on_disk.save_to(file) {
            self.error = Some(self.locale.error(error_key, error));
        }
    }

    /// Rewrite the endpoint file with the address this process listens on now.
    ///
    /// The file is shared with the dev server, so a dev server that ran before the app leaves its
    /// own address behind. A bridge following that dead port serves the graph from a second process
    /// and the app never sees the write. Returns whether a server was republished.
    pub(super) fn republish_mcp(&self) -> bool {
        let Some(server) = self.mcp_server.as_ref() else {
            return false;
        };
        if let Err(error) = server.republish() {
            logseq_todo::telemetry::warning(
                "mcp-endpoint-failed",
                "MCP endpoint could not be republished",
                Some(&format!("{error:#}")),
            );
            eprintln!("MCP endpoint could not be republished: {error:#}");
        }
        true
    }

    /// Listen again with the settings that were just changed.
    ///
    /// The old socket is closed before the new one is opened, so a fixed port can move between
    /// listeners in one process and no request is answered by a server nobody configured.
    pub(super) fn restart_mcp(&mut self, cx: &mut Context<Self>) {
        if let Some(server) = self.mcp_server.take() {
            server.stop();
        }
        if cfg!(test) {
            return;
        }
        match mcp::start(self.mcp_queue.clone(), &self.config.mcp) {
            Ok(server) => self.mcp_server = server,
            Err(error) => {
                logseq_todo::telemetry::error(
                    "mcp-listen-failed",
                    "could not start the MCP server",
                    Some(&format!("{error:#}")),
                );
                self.error = Some(self.locale.error("error-mcp-listen", error));
            }
        }
        cx.notify();
    }

    /// Follow the system's light or dark when the settings ask for it.
    fn sync_system_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.theme != Theme::System {
            return;
        }
        let dark = system_dark(window);
        if dark != self.dark {
            self.dark = dark;
            appearance::apply_theme(dark, window, cx);
            cx.notify();
        }
    }

    /// The selected row when row-action keys may act on it: the selected task is still a
    /// visible, editable row, the list itself holds the keyboard, and no editor, pane or search
    /// box is taking input.
    pub(super) fn row_action_target(&self, window: &Window, cx: &App) -> Option<usize> {
        if self.surface.is_some()
            || self.editor.is_some()
            || self.search_focused(window, cx)
            || !self.focus.is_focused(window)
        {
            return None;
        }
        let id = self.selected.as_ref()?;
        let index = self.task_index(id)?;
        let task = &self.tasks[index];
        if !self.row_editable(task) || !self.task_in_view(task) {
            return None;
        }
        // A collapsed parent hides its child rows, so the painted rows decide too.
        self.entries
            .iter()
            .any(|entry| entry.task_index() == Some(index))
            .then_some(index)
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.key == "escape" && self.calendar_popup.take().is_some() {
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if self.surface.is_some() {
            return;
        }
        let primary = (key.modifiers.platform || key.modifiers.control)
            && !key.modifiers.alt
            && !key.modifiers.shift;
        if primary && key.key == "i" {
            self.toggle_side_pane(window, cx);
            cx.stop_propagation();
            return;
        }
        if key.key == "f6" && !key.modifiers.modified() {
            self.toggle_pane_focus(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.search_focused(window, cx) {
            return;
        }
        if self.zoom_in_pane(window) && self.pane_separator_focus.is_focused(window) {
            let delta = match key.key.as_str() {
                "left" => Some(crate::ui::theme::Tokens::ZOOM_PANE_KEY_STEP),
                "right" => Some(-crate::ui::theme::Tokens::ZOOM_PANE_KEY_STEP),
                _ => None,
            };
            if let Some(delta) = delta {
                self.nudge_zoom_pane_width(delta, window, cx);
                cx.stop_propagation();
                return;
            }
        }
        let pane = self.editor.is_some();
        if pane {
            if key.key == "escape" {
                let repeat_open = self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.repeat.is_some());
                if repeat_open {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.repeat = None;
                    }
                    cx.notify();
                } else {
                    self.close_editor(window, cx);
                }
                cx.stop_propagation();
                return;
            }
            // Beside the list, the list keeps its arrows and the Zoom follows the selection.
            if !matches!(key.key.as_str(), "j" | "k" | "down" | "up")
                || !self.zoom_in_pane(window)
                || !self.focus.is_focused(window)
                || self.zoom_typing(window, cx)
                || self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.repeat.is_some())
            {
                return;
            }
        }
        if key.modifiers.control || key.modifiers.platform || key.modifiers.alt {
            return;
        }
        match key.key.as_str() {
            "/" if self.graph_open() => self.focus_search(window, cx),
            "escape" if self.clear_filter(window, cx) => {}
            "d" => self.toggle_density(cx),
            "c" => self.switch_view(View::Calendar, window, cx),
            key @ ("1" | "2" | "3" | "4") => {
                self.switch_view(
                    View::PLAN_ROWS[usize::from(key.as_bytes()[0] - b'1')],
                    window,
                    cx,
                );
            }
            "5" => self.switch_view(View::Completed, window, cx),
            "s" | "p" | "t" | "u" if is_row_action_key(key) => {
                let picker = match key.key.as_str() {
                    "s" => RowPicker::Status,
                    "p" => RowPicker::Priority,
                    "t" => RowPicker::Scheduled,
                    "u" => RowPicker::Deadline,
                    _ => unreachable!(),
                };
                let Some(index) = self.row_action_target(window, cx) else {
                    return;
                };
                let id = self.tasks[index].id().clone();
                self.row_picker = Some((
                    id,
                    RowPickerOpen {
                        picker,
                        calendar: false,
                    },
                ));
                cx.notify();
            }
            key @ ("j" | "k" | "down" | "up" | "e" | "enter" | "x" | "w" | "o")
                if key != "enter" || self.focus.is_focused(window) =>
            {
                let Some(index) = self.step_selection(key, cx) else {
                    return;
                };
                match key {
                    "j" | "k" | "down" | "up" => {
                        if pane {
                            self.show_editor(index, window, cx);
                        }
                        cx.notify();
                    }
                    "e" | "enter" => self.show_editor(index, window, cx),
                    "o" => self.jump_to_source(self.tasks[index].id().clone(), cx),
                    "x" => self.update_graph(Some((index, Change::Complete)), cx),
                    "w" => {
                        if let Some(next) = work_status(self.tasks[index].status) {
                            self.update_graph(Some((index, Change::Status(next))), cx);
                        }
                    }
                    _ => unreachable!(),
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// Whether a keystroke is one of the unmodified row-action keys (`x`, `w`, `e`, `o`, `s`, `p`,
/// `t`, `u`). Modified keystrokes are never row actions: with a filter open they keep typing.
pub(super) fn is_row_action_key(key: &gpui::Keystroke) -> bool {
    !key.modifiers.control
        && !key.modifiers.platform
        && !key.modifiers.alt
        && !key.modifiers.shift
        && matches!(
            key.key.as_str(),
            "x" | "w" | "e" | "o" | "s" | "p" | "t" | "u"
        )
}

/// Bind the keys the app's own controls listen for. `gpui_component::init` handles the shared
/// widgets; this adds the task controls layered on top.
pub(crate) fn init(cx: &mut App) {
    components::task::init(cx);
    outliner::init(cx);
    #[cfg(any(test, target_os = "macos"))]
    app_menu::init(cx);
}

/// The application menu: its commands belong to the process (macOS draws one menu bar), but each
/// one opens a page of the window, so the handlers live here rather than in `main`.
#[cfg(any(test, target_os = "macos"))]
mod app_menu {
    use super::{App, TodoApp};

    /// The view the commands act on. A menu click arrives while the menu — not the window — holds
    /// the keyboard, so the platform reports no active window and this is how the command still
    /// finds the one window the app has.
    pub(super) struct MenuTarget(pub(super) gpui::WeakEntity<TodoApp>);

    impl gpui::Global for MenuTarget {}

    pub(super) fn init(cx: &mut App) {
        cx.on_action(|_: &crate::app_menu::Quit, cx: &mut App| {
            if !dispatch(cx, |app, cx| app.request_quit(cx)) {
                cx.quit();
            }
        });
        cx.on_action(|_: &crate::app_menu::OpenSettings, cx: &mut App| {
            dispatch(cx, |app, cx| {
                app.open_page_from_menu(super::Surface::Settings, cx)
            });
        });
        cx.on_action(|_: &crate::app_menu::OpenAbout, cx: &mut App| {
            dispatch(cx, |app, cx| {
                app.open_page_from_menu(super::Surface::About, cx)
            });
        });
    }

    fn dispatch(
        cx: &mut App,
        command: impl FnOnce(&mut TodoApp, &mut gpui::Context<TodoApp>),
    ) -> bool {
        let Some(view) = cx
            .try_global::<MenuTarget>()
            .and_then(|target| target.0.upgrade())
        else {
            return false;
        };
        view.update(cx, |app, cx| command(app, cx));
        true
    }
}

/// Whether the operating system asks this window for dark colours.
fn system_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

#[cfg(test)]
mod tests;
