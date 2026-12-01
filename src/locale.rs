use std::{fmt::Display, fs, path::PathBuf};

use anyhow::{Context as _, Result};
use chrono::{Datelike, NaiveDate};
use directories::ProjectDirs;
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{TaskEditError, View, status_group};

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

    pub fn status(self, status: TaskMarker) -> &'static str {
        let marker = status_group(status);
        let zh = match marker {
            TaskMarker::Todo => "待办",
            TaskMarker::Doing => "正在做",
            TaskMarker::Now => "现在做",
            TaskMarker::Later => "稍后处理",
            TaskMarker::Wait | TaskMarker::Waiting => "等待中",
            TaskMarker::InProgress => "进行中",
            TaskMarker::Done => "已完成",
            TaskMarker::Canceled | TaskMarker::Cancelled => "已取消",
        };
        self.tr(marker.as_str(), zh)
    }

    pub fn journal(self, date: NaiveDate) -> String {
        match self {
            Self::English => format!("Journal: {}", date.format("%b %-d, %Y")),
            Self::Chinese => format!("日记：{}", date.format("%Y年%-m月%-d日")),
        }
    }

    pub fn view(self, view: View) -> &'static str {
        match view {
            View::Today => self.tr("Today", "今天"),
            View::Overdue => self.tr("Overdue", "已逾期"),
            View::Upcoming => self.tr("Upcoming", "即将到期"),
            View::Status(marker) => self.status(marker),
        }
    }

    pub fn count(self, total: usize) -> String {
        let noun = if total == 1 { "TASK" } else { "TASKS" };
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
        assert_eq!(
            Locale::Chinese.view(View::Status(TaskMarker::Wait)),
            "等待中"
        );
    }
}
