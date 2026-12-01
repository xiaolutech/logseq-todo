use std::{fmt::Display, fs, path::PathBuf};

use anyhow::{Context as _, Result};
use chrono::{Datelike, NaiveDate};
use directories::ProjectDirs;
use logseq_todo::tasks::{TaskEditError, View};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Locale {
    English,
    Chinese,
}

impl Locale {
    fn parse(value: &str) -> Option<Self> {
        let primary = value.trim().split(['-', '_', '.', '@']).next()?;
        if primary.eq_ignore_ascii_case("zh") {
            Some(Self::Chinese)
        } else if primary.eq_ignore_ascii_case("en") {
            Some(Self::English)
        } else {
            None
        }
    }

    fn settings_path() -> Option<PathBuf> {
        ProjectDirs::from("com", "Xiaolutech", "Logseq Todo")
            .map(|dirs| dirs.config_dir().join("language"))
    }

    pub fn load() -> Self {
        std::env::var("LOGSEQ_TODO_LANGUAGE")
            .ok()
            .and_then(|value| Self::parse(&value))
            .or_else(|| {
                let saved = fs::read_to_string(Self::settings_path()?).ok()?;
                Self::parse(&saved)
            })
            .or_else(|| sys_locale::get_locale().as_deref().and_then(Self::parse))
            .unwrap_or(Self::English)
    }

    pub fn save(self) -> Result<()> {
        let path = Self::settings_path().context("No configuration directory")?;
        fs::create_dir_all(path.parent().context("No configuration directory")?)?;
        fs::write(path, self.code())?;
        Ok(())
    }

    pub fn code(self) -> &'static str {
        self.tr("en", "zh-CN")
    }

    pub fn other(self) -> Self {
        match self {
            Self::English => Self::Chinese,
            Self::Chinese => Self::English,
        }
    }

    pub fn tr<'a>(self, en: &'a str, zh: &'a str) -> &'a str {
        match self {
            Self::English => en,
            Self::Chinese => zh,
        }
    }

    pub fn date(self, date: NaiveDate, weekday: bool) -> String {
        match self {
            Self::English => date
                .format(if weekday { "%A, %B %-d" } else { "%b %-d" })
                .to_string(),
            Self::Chinese => {
                let day = date.format("%-m月%-d日");
                let weekday_name = [
                    "星期一",
                    "星期二",
                    "星期三",
                    "星期四",
                    "星期五",
                    "星期六",
                    "星期日",
                ];
                if weekday {
                    format!(
                        "{day} {}",
                        weekday_name[date.weekday().num_days_from_monday() as usize]
                    )
                } else {
                    day.to_string()
                }
            }
        }
    }

    pub fn journal(self, date: NaiveDate) -> String {
        format!("{} / {}", self.tr("Journal", "日记"), self.full_date(date))
    }

    fn full_date(self, date: NaiveDate) -> String {
        date.format(self.tr("%b %-d, %Y", "%Y年%-m月%-d日"))
            .to_string()
    }

    pub fn task_date(self, date: NaiveDate, today: NaiveDate) -> String {
        if date == today {
            self.view(View::Today).to_owned()
        } else if date.year() == today.year() {
            self.date(date, false)
        } else {
            self.full_date(date)
        }
    }

    pub fn view(self, view: View) -> &'static str {
        match view {
            View::Today => self.tr("Today", "今天"),
            View::Overdue => self.tr("Overdue", "已逾期"),
            View::Upcoming => self.tr("Upcoming", "即将到期"),
            View::Status(_) => view.label(),
        }
    }

    pub fn count(self, total: usize) -> String {
        let noun = if total == 1 { "task" } else { "tasks" };
        format!("{total} {}", self.tr(noun, "项任务"))
    }

    pub fn error(self, en: &str, zh: &str, detail: impl Display) -> String {
        format!("{}: {detail:#}", self.tr(en, zh))
    }

    pub fn edit_error(self, error: &anyhow::Error) -> String {
        let Some(error_kind) = error.downcast_ref::<TaskEditError>() else {
            return self.error("Could not edit task", "无法修改任务", error);
        };
        match error_kind {
            TaskEditError::Repeating => self.tr(
                "This version can't complete repeating tasks yet. No changes were made.",
                "此版本暂不支持完成重复任务，未保存任何更改。",
            ),
            TaskEditError::InvalidTitle => self.tr(
                "Enter one non-empty line of task text.",
                "请输入一行非空的任务内容。",
            ),
            TaskEditError::Stale => self.tr(
                "This task changed in Logseq. Refresh the graph before editing it again.",
                "此任务已在 Logseq 中更改，请刷新图谱后重试。",
            ),
            TaskEditError::Metadata => self.tr(
                "Change priority or dates in Logseq, not in the task text editor.",
                "请在 Logseq 中修改优先级或日期，而不是在任务内容编辑器中修改。",
            ),
        }
        .to_owned()
    }
}

#[cfg(test)]
mod tests {
    use logseq_graph::domain::TaskMarker;

    use super::*;

    #[test]
    fn localizes_labels_and_dates() {
        assert_eq!(Locale::parse("zh_CN.UTF-8"), Some(Locale::Chinese));
        assert_eq!(Locale::parse("en-GB"), Some(Locale::English));
        assert_eq!(Locale::parse("de-DE"), None);
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        assert_eq!(Locale::English.date(date, true), "Tuesday, December 1");
        assert_eq!(Locale::Chinese.date(date, true), "12月1日 星期二");
        assert_eq!(Locale::Chinese.date(date, false), "12月1日");
        assert_eq!(Locale::Chinese.view(View::Today), "今天");
    }

    #[test]
    fn task_dates_show_year_when_different_from_today() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let future = NaiveDate::from_ymd_opt(2027, 3, 5).unwrap();
        let past = NaiveDate::from_ymd_opt(2025, 3, 5).unwrap();
        let same_year = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        assert_eq!(Locale::English.task_date(future, today), "Mar 5, 2027");
        assert_eq!(Locale::Chinese.task_date(future, today), "2027年3月5日");
        assert_eq!(Locale::English.task_date(past, today), "Mar 5, 2025");
        assert_eq!(Locale::English.task_date(same_year, today), "Dec 19");
        assert_eq!(Locale::Chinese.task_date(today, today), "今天");
    }

    #[test]
    fn keeps_status_labels_as_logseq_markers_in_both_languages() {
        for locale in [Locale::English, Locale::Chinese] {
            for marker in TaskMarker::ALL {
                let view = View::Status(marker);
                assert_eq!(locale.view(view), view.label());
            }
        }
        assert_eq!(
            Locale::Chinese.view(View::Status(TaskMarker::Wait)),
            "WAITING"
        );
        assert_eq!(
            Locale::Chinese.view(View::Status(TaskMarker::Cancelled)),
            "CANCELED"
        );
    }
}
