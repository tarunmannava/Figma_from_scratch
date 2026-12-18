//! SQLite persistence and versioned snapshot/op-log store for multi-project rooms (`F1.3`).
//!
//! Boundary rules:
//! - Parameterized queries only (no dynamic SQL string formatting).
//! - All schema changes live in numbered `migrations/*.sql` files.
//! - Restores and replays delegate all invariants to `canvas_core`.

use std::path::Path;
use std::sync::Mutex;

use canvas_core::{
    ClientId, CoreError, Document, LamportClock, NodeRecord, Op, OpId, ProjectEntry,
    ProjectEnvelope, ProjectId, ProjectSummary, SaveStatus,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");

/// Errors returned by [`ProjectStore`] operations without panicking.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Underlying SQLite failure.
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    /// Serialization or deserialization error.
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    /// Core domain validation error.
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    /// Integer or hex parsing overflow/corruption.
    #[error("corrupt integer or hash encoding")]
    CorruptEncoding,
    /// Project ID does not exist.
    #[error("project not found")]
    ProjectNotFound,
    /// Project ID already exists.
    #[error("project already exists")]
    DuplicateProject,
    /// Lock poisoned.
    #[error("store mutex poisoned")]
    LockPoisoned,
}

#[derive(Debug, Serialize, Deserialize)]
struct SnapshotPayload {
    clock: LamportClock,
    next_seq: u64,
    nodes: Vec<NodeRecord>,
    applied_ops: Vec<OpId>,
}

/// Result returned by [`ProjectStore::append_op`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendResult {
    /// `true` if newly persisted, `false` if duplicate `OpId` was already stored.
    pub newly_applied: bool,
    /// Latest persisted op sequence number for this project.
    pub head_seq: u64,
    /// Canonical `state_hash` after this operation.
    pub state_hash: u64,
}

/// Thread-safe embedded SQLite store backing isolated multi-project documents.
pub struct ProjectStore {
    conn: Mutex<Connection>,
}

impl ProjectStore {
    /// Opens or creates a file-backed SQLite store and runs pending migrations.
    ///
    /// # Errors
    /// Returns [`StoreError`] if SQLite fails to open or migrate.
    pub fn open_file(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init_conn(conn)
    }

    /// Opens an in-memory SQLite store (useful for fast isolated tests).
    ///
    /// # Errors
    /// Returns [`StoreError`] if SQLite fails to initialize or migrate.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init_conn(conn)
    }

    fn init_conn(mut conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        run_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Creates a new empty persisted project with [`SaveStatus::Saved`].
    ///
    /// # Errors
    /// Returns [`StoreError`] if the ID is invalid, duplicated, or DB write fails.
    pub fn create_project(&self, raw_id: &str, name: &str) -> Result<ProjectSummary, StoreError> {
        let id = ProjectId::parse(raw_id).ok_or(CoreError::InvalidProjectId)?;
        let clean_name = if name.trim().is_empty() {
            id.as_str().to_string()
        } else {
            name.trim().to_string()
        };

        let entry = ProjectEntry::new(id.clone(), clean_name.clone(), ClientId(0));
        let head_hash_hex = encode_hash(entry.doc.state_hash());

        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM projects WHERE id = ?1",
                params![id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Err(StoreError::DuplicateProject);
        }

        conn.execute(
            "INSERT INTO projects (id, name, head_hash, head_seq) VALUES (?1, ?2, ?3, 0)",
            params![id.as_str(), clean_name, head_hash_hex],
        )?;

        Ok(entry.summary())
    }

    /// Lists all persisted projects sorted deterministically by ID.
    ///
    /// # Errors
    /// Returns [`StoreError`] on DB failure or corrupt project state.
    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT id FROM projects ORDER BY id ASC")?;
        let ids: Vec<String> = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        drop(stmt);

        let mut summaries = Vec::with_capacity(ids.len());
        for raw in ids {
            let pid = ProjectId::parse(&raw).ok_or(CoreError::InvalidProjectId)?;
            let entry = load_project_with_conn(&conn, &pid)?;
            summaries.push(entry.summary());
        }
        Ok(summaries)
    }

    /// Loads and replays a single project from its latest snapshot + subsequent ops.
    ///
    /// # Errors
    /// Returns [`StoreError::ProjectNotFound`] or replay/DB errors.
    pub fn load_project(&self, project_id: &ProjectId) -> Result<ProjectEntry, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        load_project_with_conn(&conn, project_id)
    }

    /// Idempotently appends an operation envelope for `envelope.project_id` and updates `head_hash`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the project does not exist, op is invalid, or DB fails.
    pub fn append_op(&self, envelope: &ProjectEnvelope) -> Result<AppendResult, StoreError> {
        let mut conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let tx = conn.transaction()?;

        let meta: Option<(String, i64)> = tx
            .query_row(
                "SELECT head_hash, head_seq FROM projects WHERE id = ?1",
                params![envelope.project_id.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let (current_hash_hex, current_seq_i64) = meta.ok_or(StoreError::ProjectNotFound)?;
        let current_seq =
            u64::try_from(current_seq_i64).map_err(|_| StoreError::CorruptEncoding)?;
        let op_clock_i64 =
            i64::try_from(envelope.op.id.clock.0).map_err(|_| StoreError::CorruptEncoding)?;
        let op_client_i64 =
            i64::try_from(envelope.op.id.client.0).map_err(|_| StoreError::CorruptEncoding)?;

        let existing: Option<i64> = tx
            .query_row(
                "SELECT seq FROM project_ops WHERE project_id = ?1 AND op_clock = ?2 AND op_client = ?3",
                params![envelope.project_id.as_str(), op_clock_i64, op_client_i64],
                |row| row.get(0),
            )
            .optional()?;

        if existing.is_some() {
            let state_hash = decode_hash(&current_hash_hex)?;
            tx.commit()?;
            return Ok(AppendResult {
                newly_applied: false,
                head_seq: current_seq,
                state_hash,
            });
        }

        let mut entry = load_project_with_conn(&tx, &envelope.project_id)?;
        let applied = entry.apply_envelope(envelope)?;
        if !applied {
            let state_hash = entry.doc.state_hash();
            tx.commit()?;
            return Ok(AppendResult {
                newly_applied: false,
                head_seq: current_seq,
                state_hash,
            });
        }

        let next_seq = current_seq.saturating_add(1);
        let next_seq_i64 = i64::try_from(next_seq).map_err(|_| StoreError::CorruptEncoding)?;
        let next_hash = entry.doc.state_hash();
        let next_hash_hex = encode_hash(next_hash);
        let payload_json = serde_json::to_string(&envelope.op)?;

        tx.execute(
            "INSERT INTO project_ops (project_id, seq, op_clock, op_client, payload_json, state_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                envelope.project_id.as_str(),
                next_seq_i64,
                op_clock_i64,
                op_client_i64,
                payload_json,
                next_hash_hex
            ],
        )?;

        tx.execute(
            "UPDATE projects SET head_hash = ?1, head_seq = ?2 WHERE id = ?3",
            params![next_hash_hex, next_seq_i64, envelope.project_id.as_str()],
        )?;

        tx.commit()?;
        Ok(AppendResult {
            newly_applied: true,
            head_seq: next_seq,
            state_hash: next_hash,
        })
    }

    /// Returns `(head_seq, ops)` with every persisted op in `seq` order, for
    /// reconnect catch-up. Clients apply them idempotently, so ops they
    /// already have are skipped and only missed ops change their state.
    ///
    /// # Errors
    /// Returns [`StoreError::ProjectNotFound`] or DB/deserialization errors.
    pub fn project_ops(&self, project_id: &ProjectId) -> Result<(u64, Vec<Op>), StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let head_seq_i64: Option<i64> = conn
            .query_row(
                "SELECT head_seq FROM projects WHERE id = ?1",
                params![project_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        let head_seq_i64 = head_seq_i64.ok_or(StoreError::ProjectNotFound)?;
        let head_seq = u64::try_from(head_seq_i64).map_err(|_| StoreError::CorruptEncoding)?;

        let mut stmt = conn.prepare(
            "SELECT payload_json FROM project_ops
             WHERE project_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![project_id.as_str()], |row| row.get::<_, String>(0))?;
        let mut ops = Vec::new();
        for row in rows {
            ops.push(serde_json::from_str::<Op>(&row?)?);
        }
        Ok((head_seq, ops))
    }

    /// Returns the latest snapshot for catch-up after compaction, if any.
    ///
    /// # Errors
    /// Returns [`StoreError::ProjectNotFound`] or DB/deserialization errors.
    pub fn latest_snapshot(
        &self,
        project_id: &ProjectId,
    ) -> Result<Option<SnapshotCatchUp>, StoreError> {
        let conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM projects WHERE id = ?1",
                params![project_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::ProjectNotFound);
        }
        let row: Option<(String, String, i64)> = conn
            .query_row(
                "SELECT snapshot_json, state_hash, at_op_seq FROM project_snapshots
                 WHERE project_id = ?1 ORDER BY version_id DESC LIMIT 1",
                params![project_id.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((snapshot_json, state_hash, at_seq_i64)) = row else {
            return Ok(None);
        };
        let payload: SnapshotPayload = serde_json::from_str(&snapshot_json)?;
        Ok(Some(SnapshotCatchUp {
            at_seq: u64::try_from(at_seq_i64).map_err(|_| StoreError::CorruptEncoding)?,
            state_hash,
            clock: payload.clock,
            next_seq: payload.next_seq,
            nodes: payload.nodes,
            applied_ops: payload.applied_ops,
        }))
    }

    /// Saves a named version snapshot for `project_id` at its current `head_seq`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the project does not exist or DB fails.
    pub fn create_snapshot(&self, project_id: &ProjectId, label: &str) -> Result<u64, StoreError> {
        let mut conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let (version_id, _, _, _) = insert_snapshot(&tx, project_id, label, false)?;
        tx.commit()?;
        Ok(version_id)
    }

    /// Compacts `project_id`: durably snapshots the current head and, in the
    /// same transaction, prunes every op at or below the snapshot `seq`.
    /// Ops appended after compaction are preserved, and reopening replays
    /// snapshot + tail to the same `state_hash` (`T019`).
    ///
    /// # Errors
    /// Returns [`StoreError`] if the project does not exist or DB fails.
    pub fn compact_project(
        &self,
        project_id: &ProjectId,
        label: &str,
    ) -> Result<CompactionResult, StoreError> {
        let mut conn = self.conn.lock().map_err(|_| StoreError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let (version_id, state_hash, at_seq, pruned_ops) =
            insert_snapshot(&tx, project_id, label, true)?;
        tx.commit()?;
        Ok(CompactionResult {
            version_id,
            state_hash,
            at_seq,
            pruned_ops,
        })
    }
}

/// Latest snapshot state shipped to clients for catch-up after compaction.
/// Mirrors the stored snapshot payload plus its `seq`/hash anchors; the node
/// records carry their LWW stamps so an installing client reproduces the
/// exact server `state_hash`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotCatchUp {
    /// Op sequence the snapshot was taken at.
    pub at_seq: u64,
    /// 16-char lowercase hex `state_hash` at `at_seq`.
    pub state_hash: String,
    /// Lamport clock at snapshot time.
    pub clock: LamportClock,
    /// Next node sequence counter at snapshot time.
    pub next_seq: u64,
    /// Full node records (with stamps) at snapshot time.
    pub nodes: Vec<NodeRecord>,
    /// Op ids already applied at snapshot time.
    pub applied_ops: Vec<OpId>,
}

/// Outcome of [`ProjectStore::compact_project`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionResult {
    /// Snapshot version that now anchors replay.
    pub version_id: u64,
    /// Canonical `state_hash` stored in the snapshot.
    pub state_hash: u64,
    /// Op sequence the snapshot was taken at.
    pub at_seq: u64,
    /// Number of persisted ops pruned at or below `at_seq`.
    pub pruned_ops: u64,
}

/// Inserts a snapshot of the replayed head inside `tx`; when `prune` is set,
/// also deletes ops at or below the snapshot `seq` in the same transaction.
/// Returns `(version_id, state_hash, at_seq, pruned_ops)`.
fn insert_snapshot(
    tx: &rusqlite::Transaction<'_>,
    project_id: &ProjectId,
    label: &str,
    prune: bool,
) -> Result<(u64, u64, u64, u64), StoreError> {
    let head_seq_i64: Option<i64> = tx
        .query_row(
            "SELECT head_seq FROM projects WHERE id = ?1",
            params![project_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    let at_seq_i64 = head_seq_i64.ok_or(StoreError::ProjectNotFound)?;
    let at_seq = u64::try_from(at_seq_i64).map_err(|_| StoreError::CorruptEncoding)?;

    let parent_version: Option<i64> = tx
        .query_row(
            "SELECT version_id FROM project_snapshots WHERE project_id = ?1 ORDER BY version_id DESC LIMIT 1",
            params![project_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;

    let entry = load_project_with_conn(tx, project_id)?;
    let payload = SnapshotPayload {
        clock: entry.doc.clock,
        next_seq: entry.doc.next_seq,
        nodes: entry.doc.scene.nodes.values().cloned().collect(),
        applied_ops: entry.doc.applied_ops.iter().copied().collect(),
    };
    let snapshot_json = serde_json::to_string(&payload)?;
    let state_hash = entry.doc.state_hash();
    let state_hash_hex = encode_hash(state_hash);
    let clean_label = if label.trim().is_empty() {
        "checkpoint".to_string()
    } else {
        label.trim().to_string()
    };

    tx.execute(
        "INSERT INTO project_snapshots (project_id, parent_version_id, label, snapshot_json, state_hash, at_op_seq)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            project_id.as_str(),
            parent_version,
            clean_label,
            snapshot_json,
            state_hash_hex,
            at_seq_i64
        ],
    )?;

    let version_id =
        u64::try_from(tx.last_insert_rowid()).map_err(|_| StoreError::CorruptEncoding)?;

    let pruned_ops = if prune {
        let deleted = tx.execute(
            "DELETE FROM project_ops WHERE project_id = ?1 AND seq <= ?2",
            params![project_id.as_str(), at_seq_i64],
        )?;
        u64::try_from(deleted).map_err(|_| StoreError::CorruptEncoding)?
    } else {
        0
    };

    Ok((version_id, state_hash, at_seq, pruned_ops))
}

fn run_migrations(conn: &mut Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL
        );",
    )?;

    let migrations: &[(i64, &str, &str)] = &[(1, "0001_init", MIGRATION_0001)];
    for &(version, name, sql) in migrations {
        let applied: Option<i64> = conn
            .query_row(
                "SELECT version FROM schema_migrations WHERE version = ?1",
                params![version],
                |row| row.get(0),
            )
            .optional()?;
        if applied.is_none() {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name) VALUES (?1, ?2)",
                params![version, name],
            )?;
            tx.commit()?;
        }
    }
    Ok(())
}

fn load_project_with_conn(
    conn: &Connection,
    project_id: &ProjectId,
) -> Result<ProjectEntry, StoreError> {
    let meta: Option<(String, String)> = conn
        .query_row(
            "SELECT name, head_hash FROM projects WHERE id = ?1",
            params![project_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (name, head_hash_hex) = meta.ok_or(StoreError::ProjectNotFound)?;
    let persisted_hash = decode_hash(&head_hash_hex)?;

    let mut doc = Document::new(ClientId(0));
    let latest_snap: Option<(String, i64)> = conn
        .query_row(
            "SELECT snapshot_json, at_op_seq FROM project_snapshots
             WHERE project_id = ?1 ORDER BY version_id DESC LIMIT 1",
            params![project_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    let mut after_seq: i64 = 0;
    if let Some((snap_json, snap_seq)) = latest_snap {
        let payload: SnapshotPayload = serde_json::from_str(&snap_json)?;
        doc.clock = payload.clock;
        doc.next_seq = payload.next_seq;
        for rec in payload.nodes {
            doc.scene.nodes.insert(rec.id, rec);
        }
        for op_id in payload.applied_ops {
            doc.applied_ops.insert(op_id);
        }
        after_seq = snap_seq;
    }

    let mut stmt = conn.prepare(
        "SELECT payload_json FROM project_ops
         WHERE project_id = ?1 AND seq > ?2
         ORDER BY seq ASC",
    )?;
    let rows = stmt.query_map(params![project_id.as_str(), after_seq], |row| {
        row.get::<_, String>(0)
    })?;
    for row in rows {
        let raw_op = row?;
        let op: Op = serde_json::from_str(&raw_op)?;
        doc.apply_op(&op)?;
    }

    let live_hash = doc.state_hash();
    let save_status = if live_hash == persisted_hash {
        SaveStatus::Saved
    } else {
        SaveStatus::SaveError
    };

    Ok(ProjectEntry {
        id: project_id.clone(),
        name,
        doc,
        persisted_hash,
        save_status,
    })
}

fn encode_hash(hash: u64) -> String {
    format!("{hash:016x}")
}

fn decode_hash(hex: &str) -> Result<u64, StoreError> {
    u64::from_str_radix(hex, 16).map_err(|_| StoreError::CorruptEncoding)
}

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_core::{Command, NodeId, NodeKind};

    #[test]
    fn migrations_are_idempotent() {
        let dir = tempfile::tempdir();
        assert!(dir.is_ok());
        if let Ok(dir) = dir {
            let db_path = dir.path().join("test.db");
            let first = ProjectStore::open_file(&db_path);
            assert!(first.is_ok());
            drop(first);

            let second = ProjectStore::open_file(&db_path);
            assert!(second.is_ok());
        }
    }

    #[test]
    fn close_and_reopen_replay_matches_live_state_hash() {
        let dir = tempfile::tempdir();
        assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return;
        };
        let db_path = dir.path().join("projects.db");

        let Some(pid) = ProjectId::parse("design-alpha") else {
            return;
        };

        let mut live_doc = Document::new(ClientId(7));
        let op1 = live_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 140.0,
            height: 90.0,
            z_index: 1,
        });
        let op2 = live_doc.dispatch(&Command::MoveNode {
            id: NodeId {
                client: ClientId(7),
                seq: 1,
            },
            x: 80.0,
            y: 120.0,
        });
        let op3 = live_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Ellipse,
            x: 200.0,
            y: 50.0,
            width: 60.0,
            height: 60.0,
            z_index: 2,
        });
        assert!(op1.is_ok() && op2.is_ok() && op3.is_ok());

        let (Ok(o1), Ok(o2), Ok(o3)) = (op1, op2, op3) else {
            return;
        };

        {
            let store = ProjectStore::open_file(&db_path);
            assert!(store.is_ok());
            let Ok(store) = store else {
                return;
            };
            assert!(store.create_project("design-alpha", "Alpha").is_ok());

            let r1 = store.append_op(&ProjectEnvelope {
                project_id: pid.clone(),
                op: o1,
            });
            assert!(r1.is_ok());
            let r2 = store.append_op(&ProjectEnvelope {
                project_id: pid.clone(),
                op: o2,
            });
            assert!(r2.is_ok());

            // Snapshot mid-stream, then append another op after snapshot.
            let snap_id = store.create_snapshot(&pid, "v1");
            assert!(snap_id.is_ok());

            let r3 = store.append_op(&ProjectEnvelope {
                project_id: pid.clone(),
                op: o3,
            });
            assert!(matches!(
                r3,
                Ok(AppendResult {
                    head_seq: 3,
                    newly_applied: true,
                    ..
                })
            ));
        }

        // Reopen from disk and prove snapshot + tail ops replay to exact live state_hash.
        let reopened = ProjectStore::open_file(&db_path);
        assert!(reopened.is_ok());
        if let Ok(store) = reopened {
            let loaded = store.load_project(&pid);
            assert!(loaded.is_ok());
            if let Ok(entry) = loaded {
                assert_eq!(entry.doc.state_hash(), live_doc.state_hash());
                assert_eq!(entry.save_status, SaveStatus::Saved);
                assert_eq!(entry.doc.scene.visible_nodes().len(), 2);
            }
        }
    }

    #[test]
    fn compaction_prunes_snapshot_ops_preserves_tail_and_reopen_matches() {
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let db_path = dir.path().join("compact.db");
        let Some(pid) = ProjectId::parse("compact-a") else {
            return;
        };

        let mut live_doc = Document::new(ClientId(7));
        let Ok(op1) = live_doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 140.0,
            height: 90.0,
            z_index: 1,
        }) else {
            return;
        };
        let Ok(op2) = live_doc.dispatch(&Command::MoveNode {
            id: NodeId {
                client: ClientId(7),
                seq: 1,
            },
            x: 80.0,
            y: 120.0,
        }) else {
            return;
        };
        {
            let Ok(store) = ProjectStore::open_file(&db_path) else {
                return;
            };
            assert!(store.create_project("compact-a", "Compact").is_ok());
            for op in [&op1, &op2] {
                assert!(store
                    .append_op(&ProjectEnvelope {
                        project_id: pid.clone(),
                        op: op.clone(),
                    })
                    .is_ok());
            }
            let hash = store.load_project(&pid).map_or(0, |e| e.doc.state_hash());
            let compacted = store.compact_project(&pid, "compact-v1");
            assert!(matches!(
                compacted,
                Ok(CompactionResult {
                    at_seq: 2,
                    pruned_ops: 2,
                    ..
                })
            ));
            if let Ok(result) = &compacted {
                assert_eq!(result.state_hash, hash);
            }
            // Log is pruned to the snapshot; head seq is not rewound.
            assert!(matches!(store.project_ops(&pid), Ok((2, ref ops)) if ops.is_empty()));

            // Tail op appended after compaction must survive.
            let Ok(op3) = live_doc.dispatch(&Command::CreateNode {
                kind: NodeKind::Ellipse,
                x: 200.0,
                y: 50.0,
                width: 60.0,
                height: 60.0,
                z_index: 2,
            }) else {
                return;
            };
            assert!(store
                .append_op(&ProjectEnvelope {
                    project_id: pid.clone(),
                    op: op3,
                })
                .is_ok());
            assert!(matches!(store.project_ops(&pid), Ok((3, ref ops)) if ops.len() == 1));
        }

        // Close and reopen: snapshot + tail replay to the live hash.
        let Ok(store) = ProjectStore::open_file(&db_path) else {
            return;
        };
        let loaded = store.load_project(&pid);
        assert!(loaded.is_ok());
        if let Ok(entry) = loaded {
            assert_eq!(entry.doc.state_hash(), live_doc.state_hash());
            assert_eq!(entry.save_status, SaveStatus::Saved);
            assert_eq!(entry.doc.scene.visible_nodes().len(), 2);
        }

        // Compacting again at the new head prunes the tail too, hash stable.
        let again = store.compact_project(&pid, "compact-v2");
        assert!(matches!(
            again,
            Ok(CompactionResult {
                at_seq: 3,
                pruned_ops: 1,
                ..
            })
        ));
        if let Ok(entry) = store.load_project(&pid) {
            assert_eq!(entry.doc.state_hash(), live_doc.state_hash());
        }
    }

    #[test]
    fn project_ops_returns_persisted_log_in_order_for_catch_up() {
        let Ok(store) = ProjectStore::open_in_memory() else {
            return;
        };
        assert!(store.create_project("proj-a", "A").is_ok());
        let Some(pid) = ProjectId::parse("proj-a") else {
            return;
        };
        assert!(matches!(store.project_ops(&pid), Ok((0, ref ops)) if ops.is_empty()));
        let Some(missing) = ProjectId::parse("missing") else {
            return;
        };
        assert!(matches!(
            store.project_ops(&missing),
            Err(StoreError::ProjectNotFound)
        ));

        let mut client = Document::new(ClientId(3));
        let Ok(op1) = client.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
            z_index: 1,
        }) else {
            return;
        };
        let Ok(op2) = client.dispatch(&Command::MoveNode {
            id: NodeId {
                client: ClientId(3),
                seq: 1,
            },
            x: 40.0,
            y: 60.0,
        }) else {
            return;
        };
        let env1 = ProjectEnvelope {
            project_id: pid.clone(),
            op: op1.clone(),
        };
        assert!(store.append_op(&env1).is_ok());
        // Duplicate append must not duplicate the catch-up log entry.
        assert!(store.append_op(&env1).is_ok());
        assert!(store
            .append_op(&ProjectEnvelope {
                project_id: pid.clone(),
                op: op2.clone(),
            })
            .is_ok());

        let loaded = store.project_ops(&pid);
        assert!(
            matches!(loaded, Ok((2, ref ops)) if ops.len() == 2 && ops[0] == op1 && ops[1] == op2)
        );

        // A fresh document replaying the log converges to the live hash.
        let Ok(entry) = store.load_project(&pid) else {
            return;
        };
        let mut replayed = Document::new(ClientId(9));
        if let Ok((_, ops)) = loaded {
            for op in &ops {
                let _ = replayed.apply_op(op);
            }
        }
        assert_eq!(replayed.state_hash(), entry.doc.state_hash());
    }

    #[test]
    fn duplicate_ops_are_idempotent_and_projects_stay_isolated() {
        let store = ProjectStore::open_in_memory();
        assert!(store.is_ok());
        let Ok(store) = store else {
            return;
        };

        assert!(store.create_project("proj-a", "A").is_ok());
        assert!(store.create_project("proj-b", "B").is_ok());
        assert!(store.create_project("../bad", "Bad").is_err());

        let Some(pid_a) = ProjectId::parse("proj-a") else {
            return;
        };
        let Some(pid_b) = ProjectId::parse("proj-b") else {
            return;
        };

        let b_initial_hash = store.load_project(&pid_b).map_or(0, |e| e.doc.state_hash());
        let listed = store.list_projects();
        assert!(matches!(listed, Ok(ref items) if items.len() == 2));

        let mut client = Document::new(ClientId(3));
        let op = client.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 200.0,
            z_index: 0,
        });
        assert!(op.is_ok());
        if let Ok(op) = op {
            let env = ProjectEnvelope {
                project_id: pid_a.clone(),
                op,
            };
            let first = store.append_op(&env);
            let second = store.append_op(&env);
            assert!(matches!(
                first,
                Ok(AppendResult {
                    newly_applied: true,
                    head_seq: 1,
                    ..
                })
            ));
            assert!(matches!(
                second,
                Ok(AppendResult {
                    newly_applied: false,
                    head_seq: 1,
                    ..
                })
            ));
        }

        let b_after = store.load_project(&pid_b);
        assert!(b_after.is_ok());
        if let Ok(entry_b) = b_after {
            assert_eq!(entry_b.doc.state_hash(), b_initial_hash);
            assert_eq!(entry_b.doc.scene.visible_nodes().len(), 0);
            assert_eq!(entry_b.save_status, SaveStatus::Saved);
        }
    }
}
