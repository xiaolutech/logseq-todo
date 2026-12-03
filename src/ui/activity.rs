//! Last terminal transition per task, persisted next to the application data.
//!
//! The log is append-only text: one `key<TAB>marker<TAB>micros` line per status
//! change, where the last line for a key wins and a `0` instant marks a key that
//! is no longer terminal. Appending alone would grow the file for the lifetime
//! of a graph, so loading compacts it back to one line per live key once the log
//! is past [`MAX_LINES`] or mostly dead lines.

use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
};

use chrono::Local;
use logseq_graph::domain::TaskMarker;
use logseq_todo::tasks::{Task, status_group};

/// Rewrite the log once it holds more lines than this.
const MAX_LINES: usize = 4_096;

/// Below this many lines a rewrite saves nothing worth two syscalls.
const MIN_COMPACT_LINES: usize = 32;

/// A rewrite pays off only when it drops at least as many lines as it keeps,
/// and the log is either past its line budget or mostly dead lines.
fn needs_compaction(total: usize, live: usize) -> bool {
    total > live
        && (total > MAX_LINES || (total >= MIN_COMPACT_LINES && total > live.saturating_mul(2)))
}

/// One parsed log line.
struct Event {
    key: String,
    marker: String,
    instant: i64,
}

fn parse(line: &str) -> Option<Event> {
    let mut fields = line.split('\t');
    let key = fields.next()?;
    let marker = fields.next()?;
    let instant = fields.next()?.parse().ok()?;
    Some(Event {
        key: key.to_owned(),
        marker: marker.to_owned(),
        instant,
    })
}

/// Replace `path` with `body` through a temp file in the same directory, so a
/// reader or a crash sees either the whole old log or the whole new one.
fn write_atomic(path: &Path, body: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("No data directory"))?;
    fs::create_dir_all(parent)?;
    let name = path.file_name().map_or_else(
        || "activity".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = parent.join(format!(".{name}.{}.tmp", process::id()));
    match fs::write(&temp, body).and_then(|()| fs::rename(&temp, path)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&temp);
            Err(err)
        }
    }
}

#[derive(Default)]
pub(super) struct Activity {
    path: Option<PathBuf>,
    events: HashMap<String, (String, i64)>,
    /// Lines currently in the log, so `record` can tell when to compact.
    lines: usize,
}

impl Activity {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let path = logseq_todo::paths::activity(root)
            .ok_or_else(|| io::Error::other("No application data directory"))?;
        Self::at(path)
    }

    pub(super) fn at(path: PathBuf) -> io::Result<Self> {
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err),
        };
        let mut events = HashMap::new();
        let mut lines = 0;
        for line in source.lines() {
            lines += 1;
            let Some(event) = parse(line) else { continue };
            events.insert(event.key, (event.marker, event.instant));
        }
        let mut activity = Self {
            path: Some(path),
            events,
            lines,
        };
        activity.compact_if(lines)?;
        Ok(activity)
    }

    pub(super) fn time(&self, task: &Task) -> Option<i64> {
        self.local_time(task).max(task.logbook_time())
    }

    fn local_time(&self, task: &Task) -> Option<i64> {
        let (marker, instant) = self.events.get(&task.activity_key())?;
        (status_group(task.status).as_str() == marker && *instant > 0).then_some(*instant)
    }

    /// Keys that still answer a `time()` question; tombstones carry no state.
    fn live(&self) -> usize {
        self.events
            .values()
            .filter(|(_, instant)| *instant > 0)
            .count()
    }

    fn compact_if(&mut self, total: usize) -> io::Result<bool> {
        if !needs_compaction(total, self.live()) {
            return Ok(false);
        }
        self.compact()?;
        Ok(true)
    }

    /// Rewrite the log with one line per live key, oldest first, so the newest
    /// instant is still the last line written for it.
    fn compact(&mut self) -> io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let mut live = self
            .events
            .iter()
            .filter(|(_, (_, instant))| *instant > 0)
            .map(|(key, (marker, instant))| (key.as_str(), marker.as_str(), *instant))
            .collect::<Vec<_>>();
        live.sort_unstable_by(|left, right| left.2.cmp(&right.2).then_with(|| left.0.cmp(right.0)));
        let mut body = String::new();
        for (key, marker, instant) in &live {
            body.push_str(key);
            body.push('\t');
            body.push_str(marker);
            body.push('\t');
            body.push_str(&instant.to_string());
            body.push('\n');
        }
        let kept = live.len();
        write_atomic(&path, body.as_bytes())?;
        self.events.retain(|_, (_, instant)| *instant > 0);
        self.lines = kept;
        Ok(())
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
        let mut batch = String::new();
        if old_key != new_key {
            self.events.remove(&old_key);
            batch.push_str(&format!("{old_key}\t{}\t0\n", old.as_str()));
        }
        self.events
            .insert(new_key.clone(), (new.as_str().to_owned(), instant));
        batch.push_str(&format!("{new_key}\t{}\t{instant}\n", new.as_str()));
        self.append_batch(&batch)
    }

    /// Move locally recorded terminal timestamps across a batch of task identity changes.
    ///
    /// Reading every old timestamp before writing any new key keeps a left-shift or swap of
    /// identical idless tasks from overwriting a key another task is still moving out of.
    pub(super) fn migrate(&mut self, changes: &[(Task, Task)]) -> io::Result<()> {
        let mut moves = Vec::new();
        for (before, after) in changes {
            let old = status_group(before.status);
            let new = status_group(after.status);
            if old != new
                || !matches!(new, TaskMarker::Done | TaskMarker::Canceled)
                || before.activity_key() == after.activity_key()
            {
                continue;
            }
            if let Some(instant) = self.local_time(before) {
                moves.push((
                    before.activity_key(),
                    old.as_str().to_owned(),
                    after.activity_key(),
                    new.as_str().to_owned(),
                    instant,
                ));
            }
        }
        if moves.is_empty() {
            return Ok(());
        }
        let mut batch = String::new();
        for (old_key, old_marker, _, _, _) in &moves {
            self.events.remove(old_key);
            batch.push_str(&format!("{old_key}\t{old_marker}\t0\n"));
        }
        for (_, _, new_key, new_marker, instant) in moves {
            batch.push_str(&format!("{new_key}\t{new_marker}\t{instant}\n"));
            self.events.insert(new_key, (new_marker, instant));
        }
        self.append_batch(&batch)
    }

    fn append_batch(&mut self, batch: &str) -> io::Result<()> {
        let appended = batch.lines().count();
        let total = self.lines + appended;
        if self.compact_if(total)? {
            return Ok(());
        }
        let Some(path) = &self.path else {
            self.lines = total;
            return Ok(());
        };
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("No data directory"))?;
        fs::create_dir_all(parent)?;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(batch.as_bytes())?;
        self.lines = total;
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
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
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
        let tasks = TaskStore::open_at(&root, &tmp.path().join("index.sqlite"))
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
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
        fs::write(pages.join("A.md"), "- TODO first\n- DONE unknown\n").unwrap();
        fs::write(pages.join("B.md"), "- TODO second\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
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

    #[test]
    fn unparseable_lines_are_ignored_and_the_newest_event_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("graph.activity");
        fs::write(
            &path,
            concat!(
                "block:abc\tDONE\t100\n",
                "not an event\n",
                "block:abc\tDONE\t200\n",
                "block:def\tDONE\tnan\n",
                "block:ghi\tDOING\t250\n",
                // Appended last, so it wins even though earlier lines exist.
                "block:abc\tDONE\t300\n",
            ),
        )
        .unwrap();
        let activity = Activity::at(path.clone()).unwrap();
        assert_eq!(
            activity.events.get("block:abc"),
            Some(&("DONE".to_owned(), 300))
        );
        assert_eq!(
            activity.events.get("block:ghi"),
            Some(&("DOING".to_owned(), 250))
        );
        assert!(!activity.events.contains_key("block:def"));
        // Small enough to leave alone: loading does not touch the file.
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 6);
    }

    #[test]
    fn threshold_compaction_leaves_one_line_per_key() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("graph.activity");
        let rounds = MAX_LINES + 10;
        let mut source = String::new();
        for instant in 1..=rounds {
            source.push_str(&format!("id:a\tDONE\t{instant}\n"));
        }
        source.push_str("id:b\tDOING\t1\n");
        // A tombstone: it may be dropped, it may never answer a `time()`.
        source.push_str("id:dead\tDONE\t0\n");
        fs::write(&path, source).unwrap();
        let activity = Activity::at(path.clone()).unwrap();
        let compacted = fs::read_to_string(&path).unwrap();
        assert_eq!(compacted.lines().count(), 2);
        assert_eq!(activity.lines, 2);
        assert_eq!(
            activity.events.get("id:a"),
            Some(&("DONE".to_owned(), rounds as i64))
        );
        assert!(!activity.events.contains_key("id:dead"));
        // Oldest first, so the last line written for a key is still the newest.
        assert_eq!(compacted.lines().next(), Some("id:b\tDOING\t1"));
        let reloaded = Activity::at(path).unwrap();
        assert_eq!(reloaded.events, activity.events);
        assert_eq!(reloaded.lines, 2);
    }

    #[test]
    fn duplicate_heavy_log_compacts_below_the_line_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("graph.activity");
        let mut small = String::new();
        for instant in 1..MIN_COMPACT_LINES {
            small.push_str(&format!("id:hot\tDONE\t{instant}\n"));
        }
        fs::write(&path, &small).unwrap();
        let activity = Activity::at(path.clone()).unwrap();
        assert_eq!(activity.lines, MIN_COMPACT_LINES - 1);
        assert_eq!(
            fs::read_to_string(&path).unwrap().lines().count(),
            MIN_COMPACT_LINES - 1
        );
        let mut source = small;
        source.push_str(&format!("id:hot\tDONE\t{MIN_COMPACT_LINES}\n"));
        fs::write(&path, source).unwrap();
        let activity = Activity::at(path.clone()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);
        assert_eq!(activity.lines, 1);
        assert_eq!(
            activity.events.get("id:hot"),
            Some(&("DONE".to_owned(), MIN_COMPACT_LINES as i64))
        );
    }

    #[test]
    fn compaction_preserves_time_answers() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
        fs::write(pages.join("A.md"), "- DONE finished\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let task = store
            .list(day, false)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "finished")
            .unwrap();
        let newest = 1_764_000_000_000_000i64;
        let rounds = MAX_LINES + 5;
        let mut source = String::new();
        for instant in 1..=rounds {
            source.push_str(&format!(
                "{}\tDONE\t{}\n",
                task.activity_key(),
                newest - (rounds as i64) + instant as i64
            ));
        }
        let path = tmp.path().join("graph.activity");
        fs::write(&path, source).unwrap();
        let activity = Activity::at(path.clone()).unwrap();
        assert_eq!(activity.lines, 1);
        assert_eq!(activity.time(&task), Some(newest));
        let reloaded = Activity::at(path).unwrap();
        assert_eq!(reloaded.time(&task), Some(newest));
        assert_eq!(reloaded.events, activity.events);
    }

    #[test]
    fn repeated_records_keep_the_log_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("graph");
        let pages = root.join("pages");
        fs::create_dir_all(&pages).unwrap();
        fs::write(pages.join("A.md"), "- DONE renamed\n").unwrap();
        let mut store = TaskStore::open_at(&root, &tmp.path().join("index.sqlite")).unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let find = |store: &mut TaskStore, title: &str| {
            store
                .list(day, false)
                .unwrap()
                .into_iter()
                .find(|task| task.title == title)
                .unwrap()
        };
        let path = tmp.path().join("graph.activity");
        let seeded = 1_700_000_000_000_000i64;
        let mut before = find(&mut store, "renamed");
        fs::write(
            &path,
            format!("{}\tDONE\t{seeded}\n", before.activity_key()),
        )
        .unwrap();
        let mut activity = Activity::at(path.clone()).unwrap();
        assert_eq!(activity.lines, 1);
        for round in 0..MIN_COMPACT_LINES / 2 {
            let title = format!("renamed {round}");
            store.edit(&before, Change::Title(title.clone())).unwrap();
            let after = find(&mut store, &title);
            assert_ne!(
                before.activity_key(),
                after.activity_key(),
                "a retitled block moves its activity key"
            );
            activity.record(&before, &after).unwrap();
            before = after;
            assert!(
                activity.lines <= MIN_COMPACT_LINES,
                "record appended past the budget: {} lines",
                activity.lines
            );
            assert_eq!(
                fs::read_to_string(&path).unwrap().lines().count(),
                activity.lines
            );
        }
        assert_eq!(activity.lines, 1);
        assert_eq!(activity.events.len(), 1);
        assert_eq!(activity.time(&before), Some(seeded));
    }
}
