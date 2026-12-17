# Database & Version Control Architecture Rules

Defines the persistence model and software-factory invariants for multi-project storage (`F1.3`, `F2.1`, `F2.2`).

## 1. Storage Model (Embedded SQLite in `collab-server`)
1. `projects (id, name, head_hash, head_seq, updated_at)`
2. `project_ops (project_id, seq, op_clock, op_client, payload_json, state_hash)` — append-only operation log with `UNIQUE(project_id, op_clock, op_client)`
3. `project_snapshots (project_id, version_id, parent_version_id, label, snapshot_json, state_hash, at_op_seq)` — checkpoints and named version history

## 2. Deterministic & Factory Invariants
1. **Pure Core Boundary**: `crates/canvas-core` never imports `sqlx`, `rusqlite`, or `std::fs` (enforced by `factory/boundaries.json` `B03` and `B06`).
2. **Forward-Only Migrations**: Schema lives solely in numbered `migrations/*.sql` tested from an empty DB on every test run.
3. **Append-Only Restores**: Restoring an older version emits forward ops/checkpoints rather than deleting history.
4. **Cross-Project Isolation**: Every SQL query scopes by `project_id`; tests prove mutating or saving `Project A` never changes `Project B`'s `state_hash()` or `Saved` status.
5. **Replay Proof**: Every DB test must prove `replay(snapshot_at_k + ops[k+1..n]).state_hash() == live_doc.state_hash()` across close + reopen.
6. **No Panic / No String-Concat SQL**: All queries are parameterized and return typed `Result` errors surfaced as `SaveError`.
