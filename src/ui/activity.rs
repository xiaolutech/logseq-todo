use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use chrono::Local;
use directories::ProjectDirs;
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{Task, status_group};
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct Activity {
    path: Option<PathBuf>,
    events: HashMap<String, (String, i64)>,
}

impl Activity {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let dirs = ProjectDirs::from("com", "Xiaolutech", "Logseq Todo")
            .ok_or_else(|| io::Error::other("No application data directory"))?;
        let fingerprint = Sha256::digest(root.as_os_str().as_encoded_bytes());
        Self::at(
            dirs.data_local_dir()
                .join(format!("{fingerprint:x}.activity")),
        )
    }

    fn at(path: PathBuf) -> io::Result<Self> {
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err),
        };
        let events = source
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                let key = fields.next()?.to_owned();
                let marker = fields.next()?.to_owned();
                let instant = fields.next()?.parse().ok()?;
                Some((key, (marker, instant)))
            })
            .collect();
        Ok(Self {
            path: Some(path),
            events,
        })
    }

    pub(super) fn time(&self, task: &Task) -> Option<i64> {
        self.local_time(task).max(task.logbook_time())
    }

    fn local_time(&self, task: &Task) -> Option<i64> {
        let (marker, instant) = self.events.get(&task.activity_key())?;
        (status_group(task.status).as_str() == marker && *instant > 0).then_some(*instant)
    }

    pub(super) fn record(&mut self, before: &Task, after: &Task) -> io::Result<()> {
        let old = status_group(before.status);
        let new = status_group(after.status);
        let instant = match (old != new, new) {
            (true, TaskMarker::Done | TaskMarker::Canceled) => Local::now().timestamp_micros(),
            (true, _) if !before.is_active() => 0,
            (false, TaskMarker::Done | TaskMarker::Canceled)
                if before.activity_key() != after.activity_key() =>
            {
                let Some(instant) = self.local_time(before) else {
                    return Ok(());
                };
                instant
            }
            _ => return Ok(()),
        };
        let old_key = before.activity_key();
        let new_key = after.activity_key();
        let mut lines = String::new();
        if old_key != new_key {
            self.events.remove(&old_key);
            lines.push_str(&format!("{old_key}\t{}\t0\n", old.as_str()));
        }
        self.events
            .insert(new_key.clone(), (new.as_str().to_owned(), instant));
        lines.push_str(&format!("{new_key}\t{}\t{instant}\n", new.as_str()));
        if let Some(path) = &self.path {
            let parent = path
                .parent()
                .ok_or_else(|| io::Error::other("No data directory"))?;
            fs::create_dir_all(parent)?;
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(lines.as_bytes())?;
        }
        Ok(())
    }

    pub(super) fn groups(
        &self,
        tasks: &[Task],
        indices: impl Iterator<Item = usize>,
    ) -> Vec<Vec<usize>> {
        let (mut known, unknown): (Vec<_>, Vec<_>) = indices
            .map(|i| (i, self.time(&tasks[i])))
            .partition(|(_, time)| time.is_some());
        known.sort_by_key(|&(_, time)| std::cmp::Reverse(time));
        [known, unknown]
            .into_iter()
            .filter(|group| !group.is_empty())
            .map(|group| group.into_iter().map(|(index, _)| index).collect())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone as _};
    use logseq_todo::tasks::{Change, TaskStore};

    use super::*;

    #[test]
    fn terminal_activity_uses_newer_local_events_then_clocks_then_state_history() {
        let tmp = tempfile::tempdir().unwrap();
        let pages = tmp.path().join("pages");
        fs::create_dir(&pages).unwrap();
        fs::write(
            pages.join("A.md"),
            concat!(
                "- DONE clock\n  :logbook:\n",
                "  CLOCK: [2026-12-01 Tue 09:00]--[2026-12-01 Tue 10:00] => 01:00\n",
                "  CLOCK: [2026-12-01 Tue 09:00]--[2026-12-01 Tue 12:00:30] => 03:00:30\n",
                "  CLOCK: [2026-12-01 Tue 14:00]\n",
                "  * State \"DONE\" from \"DOING\" [2026-12-01 Tue 15:00]\n  :end:\n",
                "- DONE state\n  :LOGBOOK:\n",
                "  CLOCK: [2026-12-01 Tue 11:00]\n",
                "  * State \"DONE\" from \"DOING\" [2026-12-01 Tue 11:01]\n",
                "  * State \"DONE\" from \"TODO\" [2026-12-01 Tue 10:00]\n  :END:\n",
                "- DONE unknown\n",
                "- CANCELED canceled clock\n  :LOGBOOK:\n",
                "  CLOCK: [2026-12-01 Tue 11:00]--[2026-12-01 Tue 12:00] => 01:00\n  :END:\n",
            ),
        )
        .unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let tasks = TaskStore::open(tmp.path())
            .unwrap()
            .list(day, false)
            .unwrap();
        let find = |title| tasks.iter().find(|task| task.title == title).unwrap();
        let at = |hour, minute, second| {
            Local
                .from_local_datetime(&day.and_hms_opt(hour, minute, second).unwrap())
                .earliest()
                .unwrap()
                .timestamp_micros()
        };
        let mut activity = Activity::default();
        let clock = find("clock");
        activity
            .events
            .insert(clock.activity_key(), ("DONE".to_owned(), at(11, 0, 0)));
        assert_eq!(activity.time(clock), Some(at(12, 0, 30)));
        assert_eq!(activity.time(find("state")), Some(at(11, 1, 0)));
        assert_eq!(activity.time(find("canceled clock")), Some(at(12, 0, 0)));
        assert_eq!(activity.time(find("unknown")), None);
        activity
            .events
            .insert(clock.activity_key(), ("DONE".to_owned(), at(13, 0, 0)));
        assert_eq!(activity.time(clock), Some(at(13, 0, 0)));
        assert_eq!(
            tasks
                .iter()
                .filter(|task| task.status == TaskMarker::Done && activity.time(task).is_none())
                .count(),
            1
        );
    }

    #[test]
    fn terminal_activity_sorts_across_pages_and_keeps_unknown_last() {
        let tmp = tempfile::tempdir().unwrap();
        let pages = tmp.path().join("pages");
        fs::create_dir(&pages).unwrap();
        fs::write(pages.join("A.md"), "- TODO first\n- DONE unknown\n").unwrap();
        fs::write(pages.join("B.md"), "- TODO second\n").unwrap();
        let mut store = TaskStore::open(tmp.path()).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let path = tmp.path().join("activity");
        let mut activity = Activity::at(path.clone()).unwrap();
        let find = |store: &mut TaskStore, title| {
            store
                .list(day, false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == title)
                .unwrap()
        };
        for title in ["first", "second"] {
            let before = find(&mut store, title);
            store.edit(&before, Change::Complete).unwrap();
            let after = find(&mut store, title);
            activity.record(&before, &after).unwrap();
        }
        let activity = Activity::at(path).unwrap();
        let tasks = store.list(day, false).unwrap();
        let groups = activity.groups(&tasks, 0..tasks.len());
        assert_eq!(
            groups
                .into_iter()
                .map(|rows| rows
                    .into_iter()
                    .map(|row| tasks[row].title.as_str())
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            [vec!["second", "first"], vec!["unknown"]]
        );
    }
}
