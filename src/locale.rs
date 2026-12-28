use std::{collections::BTreeMap, fmt::Display, sync::LazyLock};

use chrono::{Datelike, NaiveDate};
use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use include_dir::{Dir, include_dir};
use logseq_graph::domain::PlanningKind;
use logseq_graph::{
    engine::{WriteError, WriteState},
    source::SourceError,
};
use logseq_todo::tasks::{
    Cadence, DateKind, Repeat, RepeatUnit, TaskEditError, View, write_error, write_state,
};

static CATALOGS: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/locales");
const DEFAULT: Locale = Locale("en");
static BUNDLES: LazyLock<BTreeMap<&str, FluentBundle<FluentResource>>> = LazyLock::new(|| {
    CATALOGS
        .dirs()
        .map(|dir| {
            let code = dir
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .expect("locale directory");
            let path = dir.path().join("main.ftl");
            let source = dir
                .get_file(path)
                .and_then(|file| file.contents_utf8())
                .expect("locale main.ftl");
            let resource = FluentResource::try_new(source.into()).expect("valid Fluent catalog");
            let mut bundle =
                FluentBundle::new_concurrent(vec![code.parse().expect("valid locale code")]);
            bundle.set_use_isolating(false);
            bundle.add_resource(resource).expect("unique Fluent keys");
            (code, bundle)
        })
        .collect()
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Locale(&'static str);

impl Locale {
    fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().split(['.', '@']).next()?.replace('_', "-");
        Self::available()
            .find(|locale| locale.0.eq_ignore_ascii_case(&normalized))
            .or_else(|| {
                let primary = normalized.split('-').next()?;
                Self::available().find(|locale| {
                    locale
                        .0
                        .split('-')
                        .next()
                        .is_some_and(|language| language.eq_ignore_ascii_case(primary))
                })
            })
    }

    pub fn available() -> impl Iterator<Item = Self> {
        BUNDLES.keys().copied().map(Self)
    }

    /// The language the app runs in: the environment's override, then the one the settings saved,
    /// then the system's, then the default.
    pub fn resolve(chosen: Option<&str>) -> Self {
        std::env::var("LOGSEQ_TODO_LANGUAGE")
            .ok()
            .and_then(|value| Self::parse(&value))
            .or_else(|| chosen.and_then(Self::parse))
            .or_else(|| sys_locale::get_locale().as_deref().and_then(Self::parse))
            .unwrap_or(DEFAULT)
    }

    pub fn code(self) -> &'static str {
        self.0
    }

    pub fn text(self, key: &str) -> String {
        self.format(key, None)
    }

    fn format(self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        [self, DEFAULT]
            .into_iter()
            .find_map(|locale| {
                let bundle = BUNDLES.get(locale.0)?;
                let pattern = bundle.get_message(key)?.value()?;
                let mut errors = Vec::new();
                let formatted = bundle.format_pattern(pattern, args, &mut errors);
                errors.is_empty().then(|| formatted.into_owned())
            })
            .unwrap_or_else(|| key.to_owned())
    }

    pub fn variable(self, key: &str, argument: &'static str, value: String) -> String {
        let mut args = FluentArgs::new();
        args.set(argument, value);
        self.format(key, Some(&args))
    }

    /// A menu label with the keyboard shortcut that also runs it, in the locale's punctuation.
    pub fn with_key(self, label: String, key: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("label", label);
        args.set("key", key.to_owned());
        self.format("with-key", Some(&args))
    }

    fn date(self, key: &str, date: NaiveDate) -> String {
        let mut args = FluentArgs::new();
        args.set("year", date.year());
        args.set("month", date.month());
        args.set("day", date.day());
        args.set("weekday", date.weekday().number_from_monday());
        self.format(key, Some(&args))
    }

    pub fn heading_date(self, date: NaiveDate) -> String {
        self.date("date-heading", date)
    }

    pub fn journal(self, date: NaiveDate) -> String {
        self.date("journal-date", date)
    }

    pub fn month(self, date: NaiveDate) -> String {
        self.date("date-month", date)
    }

    pub fn week_day(self, date: NaiveDate) -> String {
        self.date("calendar-week-day", date)
    }

    pub fn week_range(self, start: NaiveDate, end: NaiveDate) -> String {
        let mut args = FluentArgs::new();
        args.set("year", start.year());
        args.set("endDay", end.day());
        let (key, start, end) = if start.year() != end.year() {
            (
                "calendar-week-years",
                self.full_date(start),
                self.full_date(end),
            )
        } else if start.month() != end.month() {
            (
                "calendar-week-months",
                self.date("date-short", start),
                self.date("date-short", end),
            )
        } else {
            (
                "calendar-week-month",
                self.date("date-short", start),
                String::new(),
            )
        };
        args.set("start", start);
        args.set("end", end);
        self.format(key, Some(&args))
    }

    pub fn weekday_short(self, weekday: u32) -> String {
        let mut args = FluentArgs::new();
        args.set("weekday", weekday);
        self.format("weekday-short-name", Some(&args))
    }

    pub fn full_date(self, date: NaiveDate) -> String {
        self.date("date-full", date)
    }

    /// The exact planning date and start time, for the chip's hover label.
    pub fn planned_date(
        self,
        kind: PlanningKind,
        date: NaiveDate,
        time: Option<(u8, u8)>,
    ) -> String {
        let label = self.text(match kind {
            PlanningKind::Scheduled => "scheduled",
            PlanningKind::Deadline => "deadline",
        });
        match time {
            Some((hour, minute)) => {
                format!("{label} · {} {hour:02}:{minute:02}", self.full_date(date))
            }
            None => format!("{label} · {}", self.full_date(date)),
        }
    }

    /// How often a task comes back, in words: "Weekly", "every 3 days".
    pub fn repeat_rhythm(self, repeat: Repeat) -> String {
        let count = repeat.every.count;
        let key = match (count, repeat.every.unit) {
            (1, RepeatUnit::Hour) => "repeat-hourly",
            (1, RepeatUnit::Day) => "repeat-daily",
            (1, RepeatUnit::Week) => "repeat-weekly",
            (1, RepeatUnit::Month) => "repeat-monthly",
            (1, RepeatUnit::Year) => "repeat-yearly",
            (_, RepeatUnit::Hour) => "repeat-hour",
            (_, RepeatUnit::Day) => "repeat-day",
            (_, RepeatUnit::Week) => "repeat-week",
            (_, RepeatUnit::Month) => "repeat-month",
            (_, RepeatUnit::Year) => "repeat-year",
        };
        self.variable(key, "count", count.to_string())
    }

    /// A repeater's completion behaviour, named as what the write does.
    pub fn repeat_cadence(self, cadence: Cadence) -> String {
        self.text(match cadence {
            Cadence::Once => "repeat-cadence-once",
            Cadence::IfDue => "repeat-cadence-if-due",
            Cadence::UntilFuture => "repeat-cadence-until",
        })
    }

    pub fn repeat_cadence_hint(self, cadence: Cadence) -> String {
        self.text(match cadence {
            Cadence::Once => "repeat-cadence-once-hint",
            Cadence::IfDue => "repeat-cadence-if-due-hint",
            Cadence::UntilFuture => "repeat-cadence-until-hint",
        })
    }

    pub fn repeat_unit(self, unit: RepeatUnit) -> String {
        self.text(match unit {
            RepeatUnit::Hour => "repeat-unit-hour",
            RepeatUnit::Day => "repeat-unit-day",
            RepeatUnit::Week => "repeat-unit-week",
            RepeatUnit::Month => "repeat-unit-month",
            RepeatUnit::Year => "repeat-unit-year",
        })
    }

    /// The hover label of a repeater chip: the words, then the rule as written.
    /// The hover text for a repeater: how often, and the token exactly as the block wrote it.
    ///
    /// The spelling is passed in rather than re-derived, because a token can carry a `/…` warning
    /// suffix that the parts do not; re-spelling it would show the reader a narrower rule than
    /// the one in the file.
    pub fn repeat_tooltip(self, repeat: Repeat, spelling: &str) -> String {
        let mut args = FluentArgs::new();
        args.set("rhythm", self.repeat_rhythm(repeat));
        args.set("spelling", spelling);
        self.format("repeat-tooltip", Some(&args))
    }

    pub fn task_date(self, date: NaiveDate, today: NaiveDate) -> String {
        if date == today {
            self.view(View::Today)
        } else if date.year() == today.year() {
            self.date("date-short", date)
        } else {
            self.full_date(date)
        }
    }

    pub fn view(self, view: View) -> String {
        match view {
            View::Today => self.text("today"),
            View::Waiting => self.text("waiting-view"),
            View::Overdue => self.text("overdue"),
            View::Upcoming => self.text("upcoming"),
            View::Anytime => self.text("anytime"),
            View::Someday => self.text("someday"),
            View::Completed => self.text("completed"),
            View::Calendar => self.text("calendar"),
            View::Status(_) => view.label().to_owned(),
        }
    }

    pub fn view_date_tooltip(self, kind: DateKind, view: View, date: String) -> String {
        let mut args = FluentArgs::new();
        args.set(
            "kind",
            match kind {
                DateKind::Scheduled => "scheduled",
                DateKind::Deadline => "deadline",
                DateKind::Written => "journal",
            },
        );
        args.set("view", self.view(view));
        args.set("date", date);
        self.format("view-date-tooltip", Some(&args))
    }

    /// What the search box says it filters: the search narrows the view, not the whole graph, so
    /// the field names the view it is filtering rather than tasks in general.
    pub fn search_placeholder(self, view: View) -> String {
        self.variable("search-placeholder", "view", self.view(view))
    }

    pub fn count(self, key: &str, total: usize) -> String {
        let mut args = FluentArgs::new();
        args.set("count", total);
        self.format(key, Some(&args))
    }

    pub fn error(self, key: &str, detail: impl Display) -> String {
        self.variable(key, "detail", format!("{detail:#}"))
    }

    fn write_recovery(self, error: &anyhow::Error) -> Option<String> {
        let Some(WriteError::Source(error)) = write_error(error) else {
            return None;
        };
        let (key, recovery) = match error {
            SourceError::ReplacementConflict {
                recovery,
                sync_error,
                ..
            } => (
                if sync_error.is_some() {
                    "error-write-recovery-sync"
                } else {
                    "error-write-recovery"
                },
                recovery,
            ),
            SourceError::ReplacementInterrupted { recovery, .. } => {
                ("error-write-recovery-interrupted", recovery)
            }
            _ => return None,
        };
        Some(self.variable(key, "path", recovery.display().to_string()))
    }

    pub fn jump_error(self, error: &anyhow::Error) -> String {
        if let Some(graph @ WriteError::OverwrittenAfterWrite { .. }) = write_error(error) {
            return self.error("error-write-overwritten", graph);
        }
        self.write_recovery(error)
            .unwrap_or_else(|| self.error("error-open-logseq", error))
    }

    pub fn edit_error(self, error: &anyhow::Error) -> String {
        if let Some(message) = self.write_recovery(error) {
            return message;
        }
        if let Some(error) = error.downcast_ref::<TaskEditError>() {
            return match error {
                TaskEditError::InvalidTitle => self.text("error-invalid-title"),
                TaskEditError::Stale => self.text("error-stale-task"),
                TaskEditError::Metadata => self.text("error-task-metadata"),
                TaskEditError::RepeatNeedsDate => self.text("error-repeat-needs-date"),
            };
        }
        // A refused edit and one whose file was already replaced need different advice: the user
        // can retry the first, and must not retype the second. The graph error's own words name
        // the page and file that hold the new text, and only that layer is shown: `{:#}` over the
        // `anyhow` chain would repeat a cause its parent already spells out.
        match write_error(error) {
            Some(graph @ WriteError::OverwrittenAfterWrite { .. }) => {
                self.error("error-write-overwritten", graph)
            }
            Some(graph) if write_state(error) == WriteState::FileChanged => {
                self.error("error-edit-written", graph)
            }
            Some(graph @ WriteError::Source(SourceError::Io { source, .. }))
                if source.kind() == std::io::ErrorKind::PermissionDenied =>
            {
                self.error("error-edit-permission-denied", graph)
            }
            _ => self.error("error-edit-task", error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_syntax::ast::Entry;
    use logseq_graph::domain::TaskMarker;
    use logseq_todo::tasks::{Cadence, Repeat, RepeatUnit};
    use std::collections::BTreeSet;

    const ENGLISH: Locale = DEFAULT;
    const CHINESE: Locale = Locale("zh-CN");

    #[test]
    fn interrupted_replacement_names_the_recovery_file_without_claiming_success() {
        let recovery = "pages/.logseq-graph-tmp-1.saved.recovery";
        let error = anyhow::Error::new(WriteError::Source(SourceError::ReplacementInterrupted {
            path: "pages/Home.md".into(),
            recovery: recovery.into(),
            source: std::io::Error::other("replacement interrupted"),
        }));
        let english = ENGLISH.edit_error(&error);
        let chinese = CHINESE.edit_error(&error);
        assert!(
            english.contains("Could not finish") && english.contains(recovery),
            "{english}"
        );
        assert!(
            chinese.contains("未能完成替换") && chinese.contains(recovery),
            "{chinese}"
        );
        assert_eq!(ENGLISH.jump_error(&error), english);
        assert_eq!(CHINESE.jump_error(&error), chinese);
    }

    #[test]
    fn write_conflicts_name_the_recovery_file_in_both_languages() {
        let recovery = "pages/.logseq-graph-tmp-1.recovery";
        for (sync_error, en, zh) in [
            (None, "previous version is available", "被替换的版本保存在"),
            (
                Some(Box::new(SourceError::Io {
                    path: "pages".into(),
                    source: std::io::Error::other("sync failed"),
                })),
                "Check the recovery file",
                "请先检查恢复文件",
            ),
        ] {
            let error = anyhow::Error::new(WriteError::Source(SourceError::ReplacementConflict {
                path: "pages/Home.md".into(),
                recovery: recovery.into(),
                sync_error,
            }));
            let english = ENGLISH.edit_error(&error);
            let chinese = CHINESE.edit_error(&error);
            assert_eq!(ENGLISH.jump_error(&error), english);
            assert_eq!(CHINESE.jump_error(&error), chinese);
            assert!(
                english.contains(en) && english.contains(recovery),
                "{english}"
            );
            assert!(
                chinese.contains(zh) && chinese.contains(recovery),
                "{chinese}"
            );
        }
    }

    #[test]
    fn catalogs_have_matching_keys_and_missing_language_falls_back() {
        let mut keys = None;
        for dir in CATALOGS.dirs() {
            let file = dir.get_file(dir.path().join("main.ftl")).unwrap();
            let resource = FluentResource::try_new(file.contents_utf8().unwrap().into()).unwrap();
            let current = resource
                .entries()
                .filter_map(|entry| match entry {
                    Entry::Message(message) => Some(message.id.name.to_owned()),
                    _ => None,
                })
                .collect::<BTreeSet<_>>();
            if let Some(keys) = &keys {
                assert_eq!(&current, keys, "{:?}", dir.path());
            } else {
                keys = Some(current);
            }
        }
        assert_eq!(Locale("fr").text("today"), "Today");
        assert_eq!(ENGLISH.count("task-count", 1), "1 task");
        assert_eq!(ENGLISH.count("task-count", 2), "2 tasks");
        assert_eq!(CHINESE.count("task-count", 2), "2 项任务");
    }

    #[test]
    fn update_errors_include_the_detail_in_both_languages() {
        assert_eq!(
            ENGLISH.error("error-save-updates", "disk full"),
            "Could not save update settings: disk full"
        );
        assert_eq!(
            CHINESE.error("error-save-updates", "磁盘已满"),
            "无法保存更新设置：磁盘已满"
        );
        assert_eq!(
            ENGLISH.variable(
                "update-install-failed",
                "detail",
                "Installed app has no Developer ID team".into()
            ),
            "Could not install the update (Installed app has no Developer ID team). \
             You can download it from the release page."
        );
        assert_eq!(
            CHINESE.variable(
                "update-install-failed",
                "detail",
                "Installed app has no Developer ID team".into()
            ),
            "无法安装更新（Installed app has no Developer ID team）。可从发布页面下载。"
        );
    }

    #[test]
    fn view_date_tooltips_name_the_matching_kind_and_view() {
        let date = "2026-12-03 12:00";
        for (kind, view, en, zh) in [
            (
                DateKind::Scheduled,
                View::Today,
                "Shown in Today because of the scheduled date",
                "因计划日期出现在今天",
            ),
            (
                DateKind::Deadline,
                View::Overdue,
                "Shown in Overdue because of the deadline",
                "因截止日期出现在已逾期",
            ),
            (
                DateKind::Written,
                View::Upcoming,
                "Shown in Upcoming because of the journal date",
                "因日记日期出现在即将到期",
            ),
        ] {
            assert_eq!(
                ENGLISH.view_date_tooltip(kind, view, date.to_owned()),
                format!("{en} ({date})")
            );
            assert_eq!(
                CHINESE.view_date_tooltip(kind, view, date.to_owned()),
                format!("{zh}（{date}）")
            );
        }
    }

    #[test]
    fn search_placeholder_names_the_view_in_both_languages() {
        // Both catalogs name the view in their own language: the message carries the localized
        // view name instead of embedding the English one.
        assert_eq!(ENGLISH.search_placeholder(View::Today), "Filter Today…");
        assert_eq!(CHINESE.search_placeholder(View::Today), "筛选今天…");
        assert_eq!(
            ENGLISH.search_placeholder(View::Upcoming),
            "Filter Upcoming…"
        );
        assert_eq!(CHINESE.search_placeholder(View::Upcoming), "筛选即将到期…");
        assert_eq!(CHINESE.search_placeholder(View::Overdue), "筛选已逾期…");
        // A status view keeps its Logseq marker, the word its heading and the navigation show.
        assert_eq!(
            ENGLISH.search_placeholder(View::Status(TaskMarker::Doing)),
            "Filter DOING…"
        );
    }

    #[test]
    fn a_failed_edit_says_whether_the_file_already_changed() {
        use logseq_graph::domain::BlockId;
        use logseq_graph::engine::WriteError;
        use logseq_graph::index::IndexError;
        use std::path::PathBuf;

        let page = "Tasks";
        let path = PathBuf::from("/graphs/work/pages/Tasks.md");
        let changed = [
            anyhow::Error::new(WriteError::ReReadAfterWrite {
                page: page.to_owned(),
                path: path.clone(),
            }),
            anyhow::Error::new(WriteError::IndexAfterWrite {
                page: page.to_owned(),
                path: path.clone(),
                cause: IndexError::Entropy {
                    reason: "no entropy".to_owned(),
                },
            }),
        ];
        let unwritten = anyhow::Error::new(WriteError::BlockNotFound {
            id: BlockId::parse("61111111-1111-1111-1111-111111111111").unwrap(),
        });

        for error in &changed {
            for locale in [ENGLISH, CHINESE] {
                let text = locale.edit_error(error);
                // The two states must not read alike in either language: one asks for a retry, the
                // other forbids retyping and names where the new text is.
                assert_ne!(text, locale.edit_error(&unwritten), "{locale:?}: {text}");
                assert!(text.contains("Tasks.md"), "{locale:?}: {text}");
            }
            assert!(
                ENGLISH.edit_error(error).contains("already on disk"),
                "{}",
                ENGLISH.edit_error(error)
            );
            assert!(
                ENGLISH.edit_error(error).contains("Refresh"),
                "{}",
                ENGLISH.edit_error(error)
            );
            assert!(
                CHINESE.edit_error(error).contains("已写入磁盘"),
                "{}",
                CHINESE.edit_error(error)
            );
            assert!(
                CHINESE.edit_error(error).contains("刷新"),
                "{}",
                CHINESE.edit_error(error)
            );
        }
        // A wrapped graph error still says the write landed, because the chain is walked.
        let wrapped = anyhow::Error::new(WriteError::ReReadAfterWrite {
            page: page.to_owned(),
            path,
        })
        .context("while editing the task");
        let text = ENGLISH.edit_error(&wrapped);
        assert!(text.contains("already on disk"), "{text}");
        assert!(text.contains("Tasks.md"), "{text}");

        let english = ENGLISH.edit_error(&unwritten);
        let chinese = CHINESE.edit_error(&unwritten);
        assert!(english.contains("nothing was changed"), "{english}");
        assert!(english.contains("retry"), "{english}");
        assert!(chinese.contains("没有改动"), "{chinese}");
        assert!(chinese.contains("重试"), "{chinese}");
    }

    #[test]
    fn overwritten_write_asks_for_a_refresh_without_claiming_success() {
        let error = anyhow::Error::new(WriteError::OverwrittenAfterWrite {
            page: "Tasks".into(),
            path: "pages/Tasks.md".into(),
        })
        .context("while writing");
        for (locale, copy) in [
            (
                ENGLISH,
                "Refresh to see the current page before trying again",
            ),
            (CHINESE, "请先刷新并查看当前页面"),
        ] {
            let message = locale.edit_error(&error);
            assert!(message.contains(copy), "{message}");
            assert!(message.contains("Tasks.md"), "{message}");
            assert_eq!(locale.jump_error(&error), message);
        }
    }

    #[test]
    fn refused_encrypted_page_edit_explains_how_to_retry() {
        let error = anyhow::Error::new(WriteError::Source(SourceError::Io {
            path: "pages/Tasks.md".into(),
            source: std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the page is encrypted but its replacement was written in plaintext",
            ),
        }))
        .context("while editing the task");
        let english = ENGLISH.edit_error(&error);
        let chinese = CHINESE.edit_error(&error);
        assert!(english.contains("Check the page’s permissions and encryption settings"));
        assert!(chinese.contains("检查页面的权限和加密设置"));
        assert!(english.contains("Tasks.md"));
        assert!(chinese.contains("Tasks.md"));
    }

    #[test]
    fn localizes_labels_and_dates() {
        assert_eq!(Locale::parse("zh_CN.UTF-8"), Some(CHINESE));
        assert_eq!(Locale::parse("en-GB"), Some(ENGLISH));
        assert_eq!(Locale::parse("de-DE"), None);
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(ENGLISH.heading_date(date), "Tuesday, December 1");
        assert_eq!(CHINESE.heading_date(date), "12月1日 星期二");
        assert_eq!(CHINESE.date("date-short", date), "12月1日");
        assert_eq!(CHINESE.view(View::Today), "今天");
    }

    #[test]
    fn every_key_the_interface_asks_for_is_in_the_catalogs() {
        // A key with no message renders as the key itself — "save", "cancel" — which reads as a
        // half-translated app. The task controls are spelled out here because they are the ones
        // whose absence is invisible: a missing message is not an error, it is a bare word.
        let keys = [
            "save",
            "cancel",
            "repeat",
            "no-repeat",
            "repeat-needs-date",
            "repeat-every",
            "repeat-cadence",
            "repeat-cadence-once",
            "repeat-cadence-once-hint",
            "repeat-cadence-if-due",
            "repeat-cadence-if-due-hint",
            "repeat-cadence-until",
            "repeat-cadence-until-hint",
            "repeat-preview",
            "repeat-custom",
            "repeat-remove",
            "repeat-hourly",
            "repeat-daily",
            "repeat-weekly",
            "repeat-monthly",
            "repeat-yearly",
            "repeat-unit-hour",
            "repeat-unit-day",
            "repeat-unit-week",
            "repeat-unit-month",
            "repeat-unit-year",
            "shortcut-status",
            "shortcut-priority",
            "shortcut-scheduled",
            "shortcut-deadline",
        ];
        for locale in [ENGLISH, CHINESE] {
            for key in keys {
                // `repeat-preview` is the one message that takes a date; the rest are literal.
                let text = if key == "repeat-preview" {
                    locale.variable(key, "date", "Jan 1".to_owned())
                } else {
                    locale.text(key)
                };
                assert_ne!(text, key, "{locale:?} has no message for {key}");
                assert!(
                    !text.is_empty(),
                    "{locale:?} has an empty message for {key}"
                );
            }
        }
    }

    #[test]
    fn menu_labels_name_their_shortcut_in_both_languages() {
        assert_eq!(ENGLISH.with_key(ENGLISH.text("status"), "s"), "Status (s)");
        assert_eq!(CHINESE.with_key(CHINESE.text("status"), "s"), "状态（s）");
    }

    #[test]
    fn a_repeater_is_said_in_words_and_named_by_its_cadence() {
        let weekly = Repeat::new(Cadence::UntilFuture, 1, RepeatUnit::Week);
        let every_three = Repeat::new(Cadence::Once, 3, RepeatUnit::Day);
        // A single step has its own word; a count is stated as a count.
        assert_eq!(ENGLISH.repeat_rhythm(weekly), "Weekly");
        assert_eq!(CHINESE.repeat_rhythm(weekly), "每周");
        assert_eq!(ENGLISH.repeat_rhythm(every_three), "every 3 days");
        assert_eq!(CHINESE.repeat_rhythm(every_three), "每 3 天");
        for locale in [ENGLISH, CHINESE] {
            for unit in RepeatUnit::ALL {
                for count in [1, 2] {
                    let rhythm = locale.repeat_rhythm(Repeat::new(Cadence::Once, count, unit));
                    assert!(!rhythm.is_empty());
                    if count == 1 {
                        assert!(!rhythm.contains('1'), "{rhythm} names its count");
                    }
                }
            }
        }
        // Each cadence is named as what the write does, and each carries its own explanation: the
        // three differ in behaviour, which a symbol alone cannot say.
        for cadence in Cadence::ALL {
            for locale in [ENGLISH, CHINESE] {
                let name = locale.repeat_cadence(cadence);
                let hint = locale.repeat_cadence_hint(cadence);
                assert!(!name.is_empty() && !hint.is_empty());
                assert_ne!(name, hint);
            }
            assert_ne!(ENGLISH.repeat_cadence(cadence), cadence.as_str());
        }
        // The tooltip keeps the written rule beside the words, so the grammar is never hidden.
        let tooltip = ENGLISH.repeat_tooltip(weekly, &weekly.spelling());
        assert!(tooltip.contains(".+1w"), "{tooltip}");
        assert!(tooltip.contains("Weekly"), "{tooltip}");
        assert!(
            CHINESE
                .repeat_tooltip(weekly, &weekly.spelling())
                .contains(".+1w")
        );
    }

    #[test]
    fn task_dates_show_year_when_different_from_today() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let future = NaiveDate::from_ymd_opt(2027, 3, 5).unwrap();
        let past = NaiveDate::from_ymd_opt(2025, 3, 5).unwrap();
        let same_year = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        assert_eq!(ENGLISH.task_date(future, today), "Mar 5, 2027");
        assert_eq!(CHINESE.task_date(future, today), "2027年3月5日");
        assert_eq!(ENGLISH.task_date(past, today), "Mar 5, 2025");
        assert_eq!(ENGLISH.task_date(same_year, today), "Dec 19");
        assert_eq!(CHINESE.task_date(today, today), "今天");
    }

    #[test]
    fn week_titles_localize_month_and_year_boundaries() {
        let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        assert_eq!(ENGLISH.week_day(date(2026, 12, 7)), "Mon 7");
        assert_eq!(CHINESE.week_day(date(2026, 12, 7)), "周一 7日");
        assert_eq!(
            ENGLISH.week_range(date(2026, 12, 7), date(2026, 12, 13)),
            "Dec 7 – 13, 2026"
        );
        assert_eq!(
            CHINESE.week_range(date(2026, 12, 7), date(2026, 12, 13)),
            "2026年12月7日–13日"
        );
        assert_eq!(
            ENGLISH.week_range(date(2026, 11, 30), date(2026, 12, 6)),
            "Nov 30 – Dec 6, 2026"
        );
        assert_eq!(
            ENGLISH.week_range(date(2026, 12, 28), date(2027, 1, 3)),
            "Dec 28, 2026 – Jan 3, 2027"
        );
        assert_eq!(
            CHINESE.week_range(date(2026, 12, 28), date(2027, 1, 3)),
            "2026年12月28日–2027年1月3日"
        );
    }

    #[test]
    fn keeps_status_labels_as_logseq_markers_in_both_languages() {
        for locale in Locale::available() {
            for marker in TaskMarker::ALL {
                let view = View::Status(marker);
                assert_eq!(locale.view(view), view.label());
            }
        }
        assert_eq!(CHINESE.view(View::Status(TaskMarker::Wait)), "WAITING");
        assert_eq!(
            CHINESE.view(View::Status(TaskMarker::Cancelled)),
            "CANCELED"
        );
    }
}
