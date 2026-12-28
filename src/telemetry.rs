//! Local diagnostic history and optional Sentry reporting.
//!
//! The app always keeps a bounded in-memory trail of diagnostic events, so a reader can send what
//! happened even when automatic reporting is off. Automatic reporting is on by default and can be
//! turned off in Settings; a manual upload is always allowed because the reader asked for it.
//!
//! No task text, titles or properties are recorded here. Paths are redacted against the user's
//! home directory and the open graph root before they enter the trail or an event.

use std::{
    collections::VecDeque,
    env,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use sentry::protocol::{Event, Value};

/// The public client key for the `xiaolutech/logseq-todo` Sentry project.
pub const SENTRY_DSN: &str = "https://f495a0f72d2b845db7c0ef9ac567eda6@o4507662425456640.ingest.us.sentry.io/4512678643040256";

/// How many local diagnostic lines are kept for a manual upload.
const MAX_EVENTS: usize = 200;
/// Upper bound for a single detail string, so one huge error cannot fill the trail.
const MAX_DETAIL_CHARS: usize = 1_500;
/// Upper bound for the manual upload summary.
const MAX_SUMMARY_CHARS: usize = 24_000;

static AUTO_ENABLED: AtomicBool = AtomicBool::new(true);
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static EVENTS: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(MAX_EVENTS)));
static GRAPH_ROOT: LazyLock<Mutex<Option<PathBuf>>> = LazyLock::new(|| Mutex::new(None));

/// Start Sentry and record the launch settings. The guard must live until the process exits so
/// queued events can drain.
pub fn init(enabled: bool) -> sentry::ClientInitGuard {
    AUTO_ENABLED.store(enabled, Ordering::SeqCst);
    INITIALIZED.store(true, Ordering::SeqCst);
    let mut options = sentry::ClientOptions::new();
    options.release = Some(format!("logseq-todo@{}", crate::VERSION).into());
    options.environment = Some(
        if cfg!(debug_assertions) {
            "development"
        } else {
            "production"
        }
        .into(),
    );
    options.send_default_pii = false;
    // Do not send the computer's hostname.
    options.server_name = Some("logseq-todo".into());
    options.attach_stacktrace = false;
    options.before_send = Some(std::sync::Arc::new(|mut event| {
        let manual = event
            .tags
            .get("diagnostics.manual")
            .is_some_and(|value| value == "true");
        if !AUTO_ENABLED.load(Ordering::SeqCst) && !manual {
            return None;
        }
        sanitize_event(&mut event);
        Some(event)
    }));
    let guard = sentry::init((SENTRY_DSN, options));
    note(
        "app-start",
        &format!(
            "version={} os={} arch={} automatic={}",
            crate::VERSION,
            env::consts::OS,
            env::consts::ARCH,
            if enabled { "on" } else { "off" }
        ),
    );
    guard
}

/// Whether automatic diagnostic events are sent to Sentry.
pub fn enabled() -> bool {
    AUTO_ENABLED.load(Ordering::SeqCst)
}

/// Change automatic reporting at runtime (the Settings switch).
pub fn set_enabled(enabled: bool) {
    AUTO_ENABLED.store(enabled, Ordering::SeqCst);
    note("telemetry-toggled", &format!("automatic={enabled}"));
}

/// Remember the open graph so its path can be replaced with `<graph>` in diagnostics.
pub fn set_graph_root(root: Option<&Path>) {
    let mut slot = GRAPH_ROOT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *slot = root.map(Path::to_path_buf);
}

/// Record a local diagnostic line without sending it.
pub fn note(kind: &str, message: &str) {
    record(kind, "info", message, None);
}

/// Record a diagnostic event and, when automatic reporting is on, send it to Sentry.
pub fn event(kind: &str, level: sentry::Level, message: &str, detail: Option<&str>) {
    let level_name = match level {
        sentry::Level::Debug => "debug",
        sentry::Level::Info => "info",
        sentry::Level::Warning => "warning",
        sentry::Level::Error => "error",
        sentry::Level::Fatal => "fatal",
    };
    record(kind, level_name, message, detail);
    if enabled() && INITIALIZED.load(Ordering::SeqCst) {
        sentry::capture_event(build_event(kind, level, message, detail));
    }
}

/// Record an error diagnostic and send it when automatic reporting is on.
pub fn error(kind: &str, message: &str, detail: Option<&str>) {
    event(kind, sentry::Level::Error, message, detail);
}

/// Record a warning diagnostic and send it when automatic reporting is on.
pub fn warning(kind: &str, message: &str, detail: Option<&str>) {
    event(kind, sentry::Level::Warning, message, detail);
}

/// Send the local diagnostic trail once, even when automatic reporting is off.
pub fn upload_now() -> Result<(), String> {
    if !INITIALIZED.load(Ordering::SeqCst) {
        return Err("diagnostics transport is not initialized".to_owned());
    }
    let summary = summary();
    let mut event = Event {
        level: sentry::Level::Info,
        message: Some("Logseq Todo diagnostics".to_owned()),
        ..Default::default()
    };
    event
        .tags
        .insert("diagnostic.kind".into(), "manual-upload".into());
    event
        .tags
        .insert("diagnostics.manual".into(), "true".into());
    event.extra.insert("events".into(), Value::from(summary));
    event
        .extra
        .insert("version".into(), Value::from(crate::VERSION));
    event
        .extra
        .insert("os".into(), Value::from(env::consts::OS));
    event
        .extra
        .insert("arch".into(), Value::from(env::consts::ARCH));
    sentry::capture_event(event);
    let flushed = sentry::Hub::main()
        .client()
        .is_some_and(|client| client.flush(Some(Duration::from_secs(3))));
    if flushed {
        note("manual-upload", "diagnostics uploaded");
        Ok(())
    } else {
        Err("could not send diagnostics".to_owned())
    }
}

/// The current local diagnostic trail, oldest first, for tests and the manual upload.
pub fn trail() -> Vec<String> {
    EVENTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .cloned()
        .collect()
}

/// Replace the home directory and graph root with placeholders.
pub fn redact(text: &str) -> String {
    let mut redacted = text.to_owned();
    if let Some(root) = GRAPH_ROOT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|path| path.to_str())
        .filter(|root| root.len() > 1)
    {
        redacted = redacted.replace(root, "<graph>");
        if let Ok(canonical) = std::fs::canonicalize(root)
            && let Some(canonical) = canonical.to_str().filter(|path| path.len() > 1)
        {
            redacted = redacted.replace(canonical, "<graph>");
        }
    }
    for key in ["HOME", "USERPROFILE"] {
        if let Some(home) = env::var_os(key)
            && let Some(home) = home.to_str()
            && home.len() > 1
        {
            redacted = redacted.replace(home, "<home>");
        }
    }
    redacted
}

fn record(kind: &str, level: &str, message: &str, detail: Option<&str>) {
    let line = format_line(kind, level, message, detail);
    let mut events = EVENTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if events.len() == MAX_EVENTS {
        events.pop_front();
    }
    events.push_back(line);
}

fn format_line(kind: &str, level: &str, message: &str, detail: Option<&str>) -> String {
    let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let mut line = format!("{stamp} [{level}] {kind}: {}", truncate(&redact(message)));
    if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
        line.push_str(" — ");
        line.push_str(&truncate(&redact(detail)));
    }
    line
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_DETAIL_CHARS {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(MAX_DETAIL_CHARS).collect();
    short.push('…');
    short
}

fn summary() -> String {
    let events = trail();
    let joined = events.join("\n");
    if joined.chars().count() <= MAX_SUMMARY_CHARS {
        return joined;
    }
    let mut tail: Vec<char> = joined.chars().rev().take(MAX_SUMMARY_CHARS).collect();
    tail.reverse();
    tail.into_iter().collect()
}

fn build_event(
    kind: &str,
    level: sentry::Level,
    message: &str,
    detail: Option<&str>,
) -> Event<'static> {
    let mut event = Event {
        level,
        message: Some(truncate(&redact(message))),
        ..Default::default()
    };
    event.tags.insert("diagnostic.kind".into(), kind.to_owned());
    if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
        event
            .extra
            .insert("detail".into(), Value::from(truncate(&redact(detail))));
    }
    event
        .extra
        .insert("version".into(), Value::from(crate::VERSION));
    event
        .extra
        .insert("os".into(), Value::from(env::consts::OS));
    event
        .extra
        .insert("arch".into(), Value::from(env::consts::ARCH));
    event
}

fn sanitize_event(event: &mut Event<'static>) {
    if let Some(message) = &event.message {
        event.message = Some(redact(message));
    }
    if let Some(logentry) = &mut event.logentry {
        logentry.message = redact(&logentry.message);
        for param in &mut logentry.params {
            if let Value::String(text) = param {
                *text = redact(text);
            }
        }
    }
    for value in event.extra.values_mut() {
        if let Value::String(text) = value {
            *text = redact(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_home_and_graph_paths() {
        let home = env::var("HOME")
            .or_else(|_| env::var("USERPROFILE"))
            .unwrap_or_else(|_| "/home/tester".to_owned());
        let root = PathBuf::from(&home).join("graphs/work");
        set_graph_root(Some(&root));
        let redacted = redact(&format!(
            "failed to read {} and {}",
            root.join("pages/Tasks.md").display(),
            PathBuf::from(&home).join("notes.md").display()
        ));
        assert!(redacted.contains("<graph>/pages/Tasks.md"), "{redacted}");
        assert!(redacted.contains("<home>/notes.md"), "{redacted}");
        assert!(!redacted.contains(&home), "{redacted}");
        set_graph_root(None);
    }

    #[test]
    fn the_local_trail_is_bounded() {
        for index in 0..(MAX_EVENTS + 10) {
            note("test", &format!("line {index}"));
        }
        let trail = trail();
        assert_eq!(trail.len(), MAX_EVENTS);
        assert!(!trail.iter().any(|line| line.contains("line 0")));
        assert!(
            trail
                .iter()
                .any(|line| line.contains(&format!("line {}", MAX_EVENTS + 9)))
        );
    }

    #[test]
    fn manual_upload_needs_the_transport() {
        // Unit tests never initialize Sentry, so the manual button reports the missing transport
        // instead of blocking on the network.
        assert!(upload_now().is_err());
    }
}
