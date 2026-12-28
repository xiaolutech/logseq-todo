//! The app's persisted settings.
//!
//! Every choice the settings window offers lives in one JSON file, so a new setting is a new field
//! here rather than another file beside `language` and `theme`. The one-value-per-file settings the
//! app used before this module existed are read once at load and then removed, so upgrading keeps
//! the theme, density, language and update preference the user already had.

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::{paths, tasks::Horizon};

/// How the window picks light or dark.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    Light,
    Dark,
    /// Follow the operating system, read again whenever the theme is applied.
    System,
}

impl Theme {
    /// Whether the window paints dark, given what the system reports.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system_dark,
        }
    }
}

/// How much room each task row takes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

/// The port the server listens on when the settings name none.
///
/// A fixed default is what lets a client be configured once; a taken port falls back to a free one
/// rather than leaving the app without a server.
pub const DEFAULT_PORT: u16 = 41234;

/// The embedded MCP server's settings.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Mcp {
    /// Whether the client listens at all.
    pub enabled: bool,
    /// The port to listen on; `None` asks the system for a free one.
    pub port: Option<u16>,
    /// The token a client must send before its first request; `None` mints one per launch.
    pub token: Option<String>,
}

impl Default for Mcp {
    fn default() -> Self {
        Self {
            enabled: true,
            port: None,
            token: None,
        }
    }
}

/// Per-process MCP settings supplied by a development command line.
///
/// This type is deliberately not serializable: an override must never leak into the shared
/// settings file used by the GUI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McpOverride {
    pub enabled: Option<bool>,
    pub port: Option<u16>,
}

impl McpOverride {
    pub fn apply_to(self, settings: &mut Mcp) {
        if let Some(enabled) = self.enabled {
            settings.enabled = enabled;
        }
        if let Some(port) = self.port {
            settings.port = Some(port);
        }
    }
}

impl Mcp {
    /// The port to listen on: the configured one, `0` for whatever the system gives us, or the
    /// default when nothing was chosen.
    pub fn port(&self) -> Option<u16> {
        match self.port {
            Some(0) => None,
            Some(port) => Some(port),
            None => Some(DEFAULT_PORT),
        }
    }

    /// The configured token, treating blank as "mint one".
    pub fn token(&self) -> Option<&str> {
        self.token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty())
    }
}

/// Everything the settings window writes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub theme: Theme,
    pub density: Density,
    /// The language code last chosen; `None` follows the system.
    pub language: Option<String>,
    pub automatic_updates: bool,
    /// Whether diagnostic events are sent to Sentry automatically. Manual upload stays available.
    pub telemetry: bool,
    pub cards_enabled: bool,
    pub show_waiting: bool,
    pub last_seen_release_notes: Option<String>,
    /// The graph to open at startup, ahead of the one opened last.
    pub default_graph: Option<PathBuf>,
    pub mcp: Mcp,
    /// Days after today that Today also shows; held to [`Horizon`] whenever it is read.
    pub due_soon_days: i64,
    /// Days after today that Upcoming covers before Someday begins.
    pub upcoming_days: i64,
    /// The side Zoom pane's width in logical pixels; `None` uses the default formula.
    pub zoom_pane_width: Option<u32>,
}

impl Default for Config {
    fn default() -> Self {
        let horizon = Horizon::default();
        Self {
            theme: Theme::default(),
            density: Density::default(),
            language: None,
            automatic_updates: true,
            telemetry: true,
            cards_enabled: false,
            show_waiting: false,
            last_seen_release_notes: None,
            default_graph: None,
            mcp: Mcp::default(),
            due_soon_days: horizon.due_soon(),
            upcoming_days: horizon.upcoming(),
            zoom_pane_width: None,
        }
    }
}

impl Config {
    /// The windows the planning views read, with the settings held to what they can mean.
    pub fn horizon(&self) -> Horizon {
        Horizon::new(self.due_soon_days, self.upcoming_days)
    }

    /// The settings as this computer last saved them.
    ///
    /// A first run has no file yet, so the older one-value-per-file settings are read and folded in
    /// before the file is written; those files are then removed, leaving one home for each value.
    pub fn load() -> Self {
        let Some(file) = paths::settings() else {
            return Self::default();
        };
        if file.exists() {
            // A file written before the token could be set is world-readable; the next save fixes
            // it, and so does opening the app.
            restrict(&file);
            let mut config = Self::load_from(&file);
            if config.mint_token() {
                let _ = config.save_to(&file);
            }
            return config;
        }
        let legacy = Legacy::for_user();
        let mut config = Self::from_legacy(&legacy);
        config.mint_token();
        if config.save_to(&file).is_ok() {
            legacy.remove();
        }
        config
    }

    /// Mint the token once, on first run, so the endpoint a client is configured with does not
    /// change at the next launch. Returns whether one was minted.
    pub fn mint_token(&mut self) -> bool {
        if self.mcp.token.is_some() {
            return false;
        }
        self.mcp.token = Some(uuid::Uuid::new_v4().to_string());
        true
    }

    /// A missing or unreadable file is the defaults, never a failure: the app still opens.
    pub fn load_from(file: &Path) -> Self {
        fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let file = paths::settings().context("No configuration directory")?;
        self.save_to(&file)
    }

    /// Write beside the target and rename over it, so an interrupted write cannot truncate settings.
    pub fn save_to(&self, file: &Path) -> Result<()> {
        let parent = file.parent().context("No configuration directory")?;
        fs::create_dir_all(parent)?;
        let text = serde_json::to_string_pretty(self)?;
        let staging = file.with_extension("json.tmp");
        // The file can hold an MCP token, so it is the owner's alone to read from the moment it
        // exists. A mode only applies when a file is created, so a leftover staging file goes first.
        let _ = fs::remove_file(&staging);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut staged = options.open(&staging)?;
        staged.write_all(format!("{text}\n").as_bytes())?;
        staged.sync_all()?;
        drop(staged);
        fs::rename(&staging, file)?;
        Ok(())
    }

    fn from_legacy(legacy: &Legacy) -> Self {
        Self {
            theme: match read(legacy.theme.as_deref()).as_deref() {
                Some("dark") => Theme::Dark,
                _ => Theme::Light,
            },
            density: match read(legacy.density.as_deref()).as_deref() {
                Some("compact") => Density::Compact,
                _ => Density::Comfortable,
            },
            language: read(legacy.language.as_deref()).filter(|code| !code.is_empty()),
            automatic_updates: read(legacy.automatic_updates.as_deref()).as_deref() != Some("off"),
            ..Self::default()
        }
    }
}

/// The one-value-per-file settings the app wrote before this module owned them.
struct Legacy {
    language: Option<PathBuf>,
    theme: Option<PathBuf>,
    density: Option<PathBuf>,
    automatic_updates: Option<PathBuf>,
}

impl Legacy {
    fn for_user() -> Self {
        Self {
            language: paths::language(),
            theme: paths::theme(),
            density: paths::density(),
            automatic_updates: paths::automatic_updates(),
        }
    }

    /// Remove the files whose values now live in `config.json`.
    fn remove(self) {
        for file in [
            self.language,
            self.theme,
            self.density,
            self.automatic_updates,
        ]
        .into_iter()
        .flatten()
        {
            let _ = fs::remove_file(file);
        }
    }
}

/// Keep the settings file to its owner, where the platform has permissions to set.
fn restrict(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = file;
}

fn read(file: Option<&Path>) -> Option<String> {
    let text = fs::read_to_string(file?).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_config_reads_back_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        let config = Config {
            theme: Theme::System,
            density: Density::Compact,
            language: Some("zh-CN".to_owned()),
            automatic_updates: false,
            telemetry: false,
            cards_enabled: true,
            show_waiting: true,
            last_seen_release_notes: Some("0.8.0".to_owned()),
            default_graph: Some(PathBuf::from("/graphs/work")),
            mcp: Mcp {
                enabled: false,
                port: Some(41234),
                token: Some("secret".to_owned()),
            },
            due_soon_days: 5,
            upcoming_days: 30,
            zoom_pane_width: Some(520),
        };

        config.save_to(&file).unwrap();
        assert_eq!(Config::load_from(&file), config);
        assert!(
            !file.with_extension("json.tmp").exists(),
            "the staging file must not survive"
        );
    }

    #[test]
    fn the_view_windows_default_to_what_the_app_always_showed() {
        let config = Config::default();
        assert_eq!(config.horizon(), Horizon::default());
        assert_eq!(config.horizon().due_soon(), 2);
        assert_eq!(config.horizon().upcoming(), 14);

        // Settings written before the windows existed read as those defaults.
        let older = serde_json::from_str::<Config>(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(older.horizon(), Horizon::default());
    }

    #[test]
    fn a_saved_window_reads_back_and_is_held_to_its_limits() {
        let config = Config {
            due_soon_days: 5,
            upcoming_days: 30,
            ..Config::default()
        };
        assert_eq!(config.horizon(), Horizon::new(5, 30));

        let wider = Config {
            due_soon_days: 30,
            upcoming_days: 7,
            ..Config::default()
        };
        assert_eq!(
            wider.horizon(),
            Horizon::new(7, 7),
            "due soon never reaches past Upcoming"
        );
    }

    #[test]
    fn cards_are_off_in_existing_settings() {
        assert!(!serde_json::from_str::<Config>("{}").unwrap().cards_enabled);
    }

    #[test]
    fn diagnostics_default_on_and_can_be_turned_off() {
        assert!(Config::default().telemetry);
        let off = serde_json::from_str::<Config>(r#"{"telemetry":false}"#).unwrap();
        assert!(!off.telemetry);
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_world_readable_settings_file_is_tightened() {
        use std::os::unix::fs::PermissionsExt as _;

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();

        restrict(&file);

        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn the_settings_file_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        Config::default().save_to(&file).unwrap();

        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "an MCP token must not be world-readable");
    }

    #[cfg(unix)]
    #[test]
    fn a_leftover_world_readable_staging_file_does_not_carry_its_mode_over() {
        use std::os::unix::fs::PermissionsExt as _;

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        let staging = file.with_extension("json.tmp");
        fs::write(&staging, "{}").unwrap();
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o644)).unwrap();

        Config::default().save_to(&file).unwrap();

        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "an MCP token must not be world-readable");
        assert!(!staging.exists());
    }

    #[test]
    fn a_first_run_keeps_the_settings_the_old_files_held() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy = Legacy {
            language: Some(tmp.path().join("language")),
            theme: Some(tmp.path().join("theme")),
            density: Some(tmp.path().join("density")),
            automatic_updates: Some(tmp.path().join("automatic-updates")),
        };
        fs::write(legacy.language.as_ref().unwrap(), "zh-CN\n").unwrap();
        fs::write(legacy.theme.as_ref().unwrap(), "dark").unwrap();
        fs::write(legacy.density.as_ref().unwrap(), "compact").unwrap();
        fs::write(legacy.automatic_updates.as_ref().unwrap(), "off").unwrap();

        let config = Config::from_legacy(&legacy);

        assert_eq!(config.theme, Theme::Dark);
        assert_eq!(config.density, Density::Compact);
        assert_eq!(config.language.as_deref(), Some("zh-CN"));
        assert!(!config.automatic_updates);
        assert_eq!(config.mcp, Mcp::default(), "MCP keeps its own defaults");
    }

    #[test]
    fn absent_legacy_files_mean_the_old_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy = Legacy {
            language: Some(tmp.path().join("language")),
            theme: Some(tmp.path().join("theme")),
            density: Some(tmp.path().join("density")),
            automatic_updates: Some(tmp.path().join("automatic-updates")),
        };

        let config = Config::from_legacy(&legacy);

        assert_eq!(config.theme, Theme::Light);
        assert_eq!(config.density, Density::Comfortable);
        assert_eq!(config.language, None);
        assert!(config.automatic_updates);
    }

    #[test]
    fn migration_removes_the_files_it_folded_in() {
        let tmp = tempfile::tempdir().unwrap();
        let language = tmp.path().join("language");
        let theme = tmp.path().join("theme");
        fs::write(&language, "en").unwrap();
        fs::write(&theme, "dark").unwrap();
        let legacy = Legacy {
            language: Some(language.clone()),
            theme: Some(theme.clone()),
            density: None,
            automatic_updates: None,
        };

        legacy.remove();

        assert!(!language.exists());
        assert!(!theme.exists());
    }

    #[test]
    fn a_corrupt_file_opens_with_the_defaults_instead_of_failing() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        fs::write(&file, "{ not json").unwrap();

        assert_eq!(Config::load_from(&file), Config::default());
        assert_eq!(
            Config::load_from(&tmp.path().join("missing.json")),
            Config::default()
        );
    }

    #[test]
    fn a_partial_file_keeps_the_defaults_for_what_it_omits() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("config.json");
        fs::write(&file, r#"{"theme":"dark"}"#).unwrap();

        let config = Config::load_from(&file);

        assert_eq!(config.theme, Theme::Dark);
        assert!(config.automatic_updates, "update checks stay on");
        assert_eq!(config.mcp, Mcp::default());
    }

    #[test]
    fn a_server_without_a_port_listens_on_the_default_one() {
        let unset = Mcp::default();
        assert_eq!(unset.port(), Some(DEFAULT_PORT));

        let chosen = Mcp {
            port: Some(41999),
            ..Mcp::default()
        };
        assert_eq!(chosen.port(), Some(41999));

        let any = Mcp {
            port: Some(0),
            ..Mcp::default()
        };
        assert_eq!(any.port(), None, "zero asks the system for a free port");
    }

    #[test]
    fn a_token_is_minted_once_and_then_kept() {
        let mut config = Config::default();
        assert!(config.mint_token());
        let minted = config.mcp.token.clone().unwrap();
        assert!(!minted.is_empty());

        assert!(!config.mint_token(), "an existing token is not replaced");
        assert_eq!(config.mcp.token.as_deref(), Some(minted.as_str()));
    }

    #[test]
    fn blank_mcp_values_fall_back_to_a_chosen_port_and_token() {
        let mcp = Mcp {
            enabled: true,
            port: Some(0),
            token: Some("   ".to_owned()),
        };
        assert_eq!(mcp.port(), None, "zero asks the system for a free port");
        assert_eq!(mcp.token(), None);

        let mcp = Mcp {
            enabled: true,
            port: Some(41234),
            token: Some(" secret ".to_owned()),
        };
        assert_eq!(mcp.port(), Some(41234));
        assert_eq!(mcp.token(), Some("secret"));
    }

    #[test]
    fn following_the_system_resolves_both_ways() {
        assert!(Theme::System.is_dark(true));
        assert!(!Theme::System.is_dark(false));
        assert!(Theme::Dark.is_dark(false));
        assert!(!Theme::Light.is_dark(true));
    }
}
