//! Machine-local coordination state beside the graph (ADR-0015).
//!
//! The graph is shared Markdown. Leases, fencing counters, retry keys and the audit of who wrote
//! what are not knowledge, so none of them enters a block. This sidecar is SQLite with WAL under
//! `config_dir()`, one file per graph, keyed the way `paths::index` keys its cache. Losing the
//! cache is allowed; losing this file expires every lease.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

/// Default lease lifetime in seconds. Tuning, not an ADR decision (ADR-0015 "Not decided here").
pub const DEFAULT_TTL_SECS: u64 = 120;

/// Seconds since the Unix epoch. All sidecar timestamps use this clock.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A task lease granted by this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    pub lease_id: String,
    pub task_id: String,
    /// The task identity at claim time. A rewrite that changes it is reported, never guessed.
    pub anchor: String,
    pub fencing_token: u64,
    pub actor_id: String,
    pub pid: u32,
    pub worktree: Option<String>,
    pub expires_at: u64,
}

/// Refusals a caller can act on. The MCP layer translates these into its own failure codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidecarError {
    /// No config directory, or the state file could not be opened.
    StoreUnavailable,
    /// Another live lease holds the task.
    LeaseHeld { expires_at: u64 },
    /// The caller's fencing token is stale or the lease is gone.
    FencingRejected { current: u64 },
    /// The task no longer matches the anchor recorded at claim time.
    AnchorMissing,
    /// No such lease.
    NotFound,
    /// The state file refused the statement.
    Sql(String),
}

impl fmt::Display for SidecarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StoreUnavailable => write!(f, "no configuration directory for the sidecar"),
            Self::LeaseHeld { expires_at } => write!(f, "task is leased until {expires_at}"),
            Self::FencingRejected { current } => {
                write!(f, "fencing token rejected; current token is {current}")
            }
            Self::AnchorMissing => write!(f, "task anchor is missing; re-bind by hand"),
            Self::NotFound => write!(f, "no such lease"),
            Self::Sql(message) => write!(f, "sidecar sqlite error: {message}"),
        }
    }
}

impl std::error::Error for SidecarError {}

impl From<rusqlite::Error> for SidecarError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error.to_string())
    }
}

/// The per-graph sidecar. One writer transaction at a time; WAL keeps readers out of its way.
pub struct Sidecar {
    conn: Connection,
}

impl Sidecar {
    /// Open the sidecar for `root` at its configured path, creating it if needed.
    pub fn open(root: &Path) -> Result<Self, SidecarError> {
        let path = crate::paths::sidecar(root).ok_or(SidecarError::StoreUnavailable)?;
        Self::open_at(path)
    }

    /// Open an explicit path. Used by tests, which must not touch the user's real config dir.
    pub fn open_at(path: impl AsRef<Path>) -> Result<Self, SidecarError> {
        let path: PathBuf = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| SidecarError::StoreUnavailable)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS leases (
                lease_id      TEXT PRIMARY KEY,
                task_id       TEXT NOT NULL,
                anchor        TEXT NOT NULL,
                fencing_token INTEGER NOT NULL,
                actor_id      TEXT NOT NULL,
                pid           INTEGER NOT NULL,
                worktree      TEXT,
                expires_at    INTEGER NOT NULL,
                created_at    INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS leases_by_task ON leases(task_id);
             CREATE TABLE IF NOT EXISTS fencing (
                task_id TEXT PRIMARY KEY,
                token   INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS idempotency (
                key       TEXT PRIMARY KEY,
                actor_id  TEXT NOT NULL,
                created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS audit (
                id       INTEGER PRIMARY KEY AUTOINCREMENT,
                at       INTEGER NOT NULL,
                task_id  TEXT,
                lease_id TEXT,
                actor_id TEXT NOT NULL,
                event    TEXT NOT NULL,
                detail   TEXT
             );",
        )?;
        Ok(Self { conn })
    }

    /// Claim a task: reclaim dead leases, take the lease and advance fencing in one transaction,
    /// before the caller touches Markdown (ADR-0015:19-21).
    // The claim carries the task, its anchor, the caller identity, worktree and clock deliberately;
    // a request struct would only hide the ADR's fields behind another type.
    #[allow(clippy::too_many_arguments)]
    pub fn claim(
        &mut self,
        task_id: &str,
        anchor: &str,
        actor_id: &str,
        pid: u32,
        worktree: Option<&str>,
        ttl_secs: u64,
        now: u64,
    ) -> Result<Lease, SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        reclaim_expired_in(&tx, now)?;

        let held: Option<u64> = tx
            .query_row(
                "SELECT expires_at FROM leases WHERE task_id = ?1 AND expires_at > ?2 LIMIT 1",
                params![task_id, now],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(expires_at) = held {
            return Err(SidecarError::LeaseHeld { expires_at });
        }

        let current: u64 = tx
            .query_row(
                "SELECT token FROM fencing WHERE task_id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let token = current + 1;
        tx.execute(
            "INSERT INTO fencing(task_id, token) VALUES(?1, ?2)
             ON CONFLICT(task_id) DO UPDATE SET token = excluded.token",
            params![task_id, token],
        )?;

        let lease_id = uuid::Uuid::new_v4().to_string();
        let expires_at = expiry(now, ttl_secs);
        tx.execute(
            "INSERT INTO leases(lease_id, task_id, anchor, fencing_token, actor_id, pid,
                                worktree, expires_at, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                lease_id, task_id, anchor, token, actor_id, pid, worktree, expires_at, now
            ],
        )?;
        audit_in(
            &tx,
            Some(task_id),
            Some(&lease_id),
            actor_id,
            "claim",
            worktree,
            now,
        )?;
        tx.commit()?;

        Ok(Lease {
            lease_id,
            task_id: task_id.to_string(),
            anchor: anchor.to_string(),
            fencing_token: token,
            actor_id: actor_id.to_string(),
            pid,
            worktree: worktree.map(str::to_string),
            expires_at,
        })
    }

    /// Move a lease to a new task reference after our own write renames it.
    ///
    /// An idless task's `reference_id()` changes when a status write changes its marker. Without
    /// this, the old key would keep the lease and the new key would look unowned, letting a late
    /// write bypass fencing. Only a rebind after our own write may call this; an external rewrite
    /// must stay `anchor_missing` (ADR-0015:40-42).
    pub fn rekey(
        &mut self,
        old_task_id: &str,
        new_task_id: &str,
        now: u64,
    ) -> Result<Option<Lease>, SidecarError> {
        if old_task_id == new_task_id {
            return Ok(None);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<Lease> = tx
            .query_row(
                "SELECT lease_id, task_id, anchor, fencing_token, actor_id, pid, worktree, expires_at
                 FROM leases WHERE task_id = ?1 AND expires_at > ?2",
                params![old_task_id, now],
                |row| {
                    Ok(Lease {
                        lease_id: row.get(0)?,
                        task_id: row.get(1)?,
                        anchor: row.get(2)?,
                        fencing_token: row.get(3)?,
                        actor_id: row.get(4)?,
                        pid: row.get(5)?,
                        worktree: row.get(6)?,
                        expires_at: row.get(7)?,
                    })
                },
            )
            .optional()?;
        let Some(lease) = row else {
            return Ok(None);
        };
        let occupied: Option<u64> = tx
            .query_row(
                "SELECT expires_at FROM leases WHERE task_id = ?1 AND expires_at > ?2 LIMIT 1",
                params![new_task_id, now],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(expires_at) = occupied {
            return Err(SidecarError::LeaseHeld { expires_at });
        }
        let token = current_token(&tx, old_task_id)?;
        tx.execute(
            "UPDATE leases SET task_id = ?1, anchor = ?2 WHERE lease_id = ?3",
            params![new_task_id, new_task_id, lease.lease_id],
        )?;
        tx.execute(
            "DELETE FROM fencing WHERE task_id = ?1",
            params![old_task_id],
        )?;
        tx.execute(
            "INSERT INTO fencing(task_id, token) VALUES(?1, ?2)
             ON CONFLICT(task_id) DO UPDATE SET token = excluded.token",
            params![new_task_id, token],
        )?;
        audit_in(
            &tx,
            Some(new_task_id),
            Some(&lease.lease_id),
            &lease.actor_id,
            "rekey",
            Some(old_task_id),
            now,
        )?;
        tx.commit()?;
        Ok(Some(Lease {
            task_id: new_task_id.to_string(),
            anchor: new_task_id.to_string(),
            ..lease
        }))
    }

    /// Refresh a live lease. Touches only the sidecar, never Markdown.
    pub fn heartbeat(
        &mut self,
        lease_id: &str,
        fencing_token: u64,
        ttl_secs: u64,
        now: u64,
    ) -> Result<Lease, SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let lease = lease_row(&tx, lease_id)?;
        let current = current_token(&tx, &lease.task_id)?;
        if current != fencing_token || lease.expires_at <= now {
            return Err(SidecarError::FencingRejected { current });
        }
        let expires_at = expiry(now, ttl_secs);
        tx.execute(
            "UPDATE leases SET expires_at = ?1 WHERE lease_id = ?2",
            params![expires_at, lease_id],
        )?;
        audit_in(
            &tx,
            Some(&lease.task_id),
            Some(lease_id),
            &lease.actor_id,
            "heartbeat",
            None,
            now,
        )?;
        tx.commit()?;

        Ok(Lease {
            expires_at,
            ..lease
        })
    }

    /// Give up a lease. The fencing counter is not decremented: a late write from the old token
    /// must stay rejected after the next claim.
    pub fn release(
        &mut self,
        lease_id: &str,
        fencing_token: u64,
        reason: &str,
        now: u64,
    ) -> Result<(), SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let lease = lease_row(&tx, lease_id)?;
        let current = current_token(&tx, &lease.task_id)?;
        if current != fencing_token || lease.fencing_token != fencing_token {
            return Err(SidecarError::FencingRejected { current });
        }
        tx.execute("DELETE FROM leases WHERE lease_id = ?1", params![lease_id])?;
        audit_in(
            &tx,
            Some(&lease.task_id),
            Some(lease_id),
            &lease.actor_id,
            "release",
            Some(reason),
            now,
        )?;
        Ok(tx.commit()?)
    }

    /// Delete every lease whose heartbeat stopped. A claim calls this too, so no background
    /// timer is needed for correctness; a periodic caller only makes recovery sooner.
    pub fn reclaim_expired(&mut self, now: u64) -> Result<usize, SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = reclaim_expired_in(&tx, now)?;
        tx.commit()?;
        Ok(count)
    }

    /// The live lease for a task, if any. Lets a write refuse when a token was not supplied.
    pub fn lease_for(&self, task_id: &str, now: u64) -> Result<Option<Lease>, SidecarError> {
        self.conn
            .query_row(
                "SELECT lease_id, task_id, anchor, fencing_token, actor_id, pid, worktree, expires_at
                 FROM leases WHERE task_id = ?1 AND expires_at > ?2",
                params![task_id, now],
                |row| {
                    Ok(Lease {
                        lease_id: row.get(0)?,
                        task_id: row.get(1)?,
                        anchor: row.get(2)?,
                        fencing_token: row.get(3)?,
                        actor_id: row.get(4)?,
                        pid: row.get(5)?,
                        worktree: row.get(6)?,
                        expires_at: row.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// Check that a write still owns the task. `anchor` is the caller's freshly resolved task id;
    /// a mismatch means the block was rewritten or moved and a human must re-bind it.
    pub fn check(
        &self,
        task_id: &str,
        fencing_token: u64,
        anchor: &str,
        now: u64,
    ) -> Result<(), SidecarError> {
        let row: Option<(String, u64, u64)> = self
            .conn
            .query_row(
                "SELECT anchor, fencing_token, expires_at FROM leases WHERE task_id = ?1",
                params![task_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((stored_anchor, token, expires_at)) = row else {
            let current = self
                .conn
                .query_row(
                    "SELECT token FROM fencing WHERE task_id = ?1",
                    params![task_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(0);
            return Err(SidecarError::FencingRejected { current });
        };
        if token != fencing_token || expires_at <= now {
            return Err(SidecarError::FencingRejected { current: token });
        }
        if stored_anchor != anchor {
            return Err(SidecarError::AnchorMissing);
        }
        Ok(())
    }

    /// Record a retry key. Returns `true` only for the first caller; the key lives here, never in
    /// Markdown (ADR-0016).
    pub fn record_op(&mut self, key: &str, actor_id: &str, now: u64) -> Result<bool, SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO idempotency(key, actor_id, created_at) VALUES(?1, ?2, ?3)",
            params![key, actor_id, now],
        )?;
        tx.commit()?;
        Ok(inserted == 1)
    }

    /// Append an audit event. Writes that take a lease already record their own events.
    pub fn audit(
        &mut self,
        task_id: Option<&str>,
        lease_id: Option<&str>,
        actor_id: &str,
        event: &str,
        detail: Option<&str>,
        now: u64,
    ) -> Result<(), SidecarError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        audit_in(&tx, task_id, lease_id, actor_id, event, detail, now)?;
        Ok(tx.commit()?)
    }
}

/// SQLite INTEGER is signed; keep timestamps inside i64 even for absurd TTLs.
fn expiry(now: u64, ttl_secs: u64) -> u64 {
    now.saturating_add(ttl_secs.max(1)).min(i64::MAX as u64)
}

fn current_token(tx: &Transaction<'_>, task_id: &str) -> Result<u64, SidecarError> {
    Ok(tx
        .query_row(
            "SELECT token FROM fencing WHERE task_id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

fn lease_row(tx: &Transaction<'_>, lease_id: &str) -> Result<Lease, SidecarError> {
    tx.query_row(
        "SELECT lease_id, task_id, anchor, fencing_token, actor_id, pid, worktree, expires_at
         FROM leases WHERE lease_id = ?1",
        params![lease_id],
        |row| {
            Ok(Lease {
                lease_id: row.get(0)?,
                task_id: row.get(1)?,
                anchor: row.get(2)?,
                fencing_token: row.get(3)?,
                actor_id: row.get(4)?,
                pid: row.get(5)?,
                worktree: row.get(6)?,
                expires_at: row.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or(SidecarError::NotFound)
}

fn reclaim_expired_in(tx: &Transaction<'_>, now: u64) -> Result<usize, SidecarError> {
    let expired: Vec<(String, String, String)> = tx
        .prepare("SELECT lease_id, task_id, actor_id FROM leases WHERE expires_at <= ?1")?
        .query_map(params![now], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (lease_id, _, _) in &expired {
        tx.execute("DELETE FROM leases WHERE lease_id = ?1", params![lease_id])?;
    }
    for (lease_id, task_id, actor_id) in &expired {
        audit_in(
            tx,
            Some(task_id),
            Some(lease_id),
            actor_id,
            "reclaim",
            None,
            now,
        )?;
    }
    Ok(expired.len())
}

fn audit_in(
    tx: &Transaction<'_>,
    task_id: Option<&str>,
    lease_id: Option<&str>,
    actor_id: &str,
    event: &str,
    detail: Option<&str>,
    now: u64,
) -> Result<(), SidecarError> {
    tx.execute(
        "INSERT INTO audit(at, task_id, lease_id, actor_id, event, detail)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![now, task_id, lease_id, actor_id, event, detail],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sidecar(dir: &std::path::Path) -> Sidecar {
        Sidecar::open_at(dir.join("state.sqlite")).unwrap()
    }

    #[test]
    fn a_lease_follows_our_own_reference_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        let lease = state
            .claim("old-ref", "old-ref", "agent-a", 1, None, 30, 0)
            .unwrap();
        let moved = state.rekey("old-ref", "new-ref", 1).unwrap().unwrap();
        assert_eq!(moved.fencing_token, lease.fencing_token);
        assert!(state.lease_for("old-ref", 1).unwrap().is_none());
        state
            .check("new-ref", lease.fencing_token, "new-ref", 2)
            .unwrap();
    }

    #[test]
    fn a_live_lease_can_be_looked_up_by_task() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        let lease = state
            .claim("task-1", "a", "agent-a", 1, None, 30, 100)
            .unwrap();
        assert_eq!(
            state
                .lease_for("task-1", 100)
                .unwrap()
                .unwrap()
                .fencing_token,
            lease.fencing_token
        );
    }

    #[test]
    fn a_live_lease_blocks_a_second_claim() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        let lease = state
            .claim("task-1", "anchor-1", "agent-a", 1, Some("/work"), 30, 100)
            .unwrap();
        assert_eq!(lease.fencing_token, 1);
        assert_eq!(
            state.claim("task-1", "anchor-1", "agent-b", 2, None, 30, 101),
            Err(SidecarError::LeaseHeld { expires_at: 130 })
        );
    }

    #[test]
    fn release_keeps_the_fencing_counter_advancing() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        let first = state
            .claim("task-1", "a", "agent-a", 1, None, 30, 0)
            .unwrap();
        state
            .release(&first.lease_id, first.fencing_token, "done", 1)
            .unwrap();
        assert_eq!(
            state.check("task-1", first.fencing_token, "a", 2),
            Err(SidecarError::FencingRejected { current: 1 })
        );
        let second = state
            .claim("task-1", "a", "agent-b", 2, None, 30, 3)
            .unwrap();
        assert_eq!(second.fencing_token, 2);
    }

    #[test]
    fn heartbeat_extends_a_live_lease() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        let lease = state
            .claim("task-1", "a", "agent-a", 1, None, 30, 0)
            .unwrap();
        let refreshed = state
            .heartbeat(&lease.lease_id, lease.fencing_token, 30, 25)
            .unwrap();
        assert_eq!(refreshed.expires_at, 55);
        state.check("task-1", lease.fencing_token, "a", 40).unwrap();
    }

    #[test]
    fn reclaim_returns_a_dead_lease_and_the_next_claim_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        state
            .claim("task-1", "a", "agent-a", 1, None, 10, 0)
            .unwrap();
        assert_eq!(state.reclaim_expired(11).unwrap(), 1);
        assert_eq!(
            state.check("task-1", 1, "a", 12),
            Err(SidecarError::FencingRejected { current: 1 })
        );
        let next = state
            .claim("task-1", "a", "agent-b", 2, None, 10, 13)
            .unwrap();
        assert_eq!(next.fencing_token, 2);
    }

    #[test]
    fn a_rewritten_task_is_flagged_for_a_human() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        state
            .claim("task-1", "anchor-1", "agent-a", 1, None, 30, 0)
            .unwrap();
        assert_eq!(
            state.check("task-1", 1, "anchor-2", 1),
            Err(SidecarError::AnchorMissing)
        );
    }

    #[test]
    fn an_op_key_is_recorded_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = sidecar(dir.path());
        assert!(state.record_op("op-1", "agent-a", 0).unwrap());
        assert!(!state.record_op("op-1", "agent-a", 1).unwrap());
    }

    #[test]
    fn deleting_the_sidecar_expires_every_lease() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite");
        {
            let mut state = Sidecar::open_at(&path).unwrap();
            state
                .claim("task-1", "a", "agent-a", 1, None, u64::MAX, 0)
                .unwrap();
        }
        std::fs::remove_file(&path).unwrap();
        let mut state = Sidecar::open_at(&path).unwrap();
        let fresh = state
            .claim("task-1", "a", "agent-b", 2, None, 30, 1)
            .unwrap();
        assert_eq!(fresh.fencing_token, 1);
    }
}
