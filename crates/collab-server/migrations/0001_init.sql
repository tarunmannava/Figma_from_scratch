CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    head_hash TEXT NOT NULL,
    head_seq INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS project_ops (
    project_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    op_clock INTEGER NOT NULL,
    op_client INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    state_hash TEXT NOT NULL,
    PRIMARY KEY (project_id, seq),
    UNIQUE (project_id, op_clock, op_client),
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS project_snapshots (
    project_id TEXT NOT NULL,
    version_id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_version_id INTEGER,
    label TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    state_hash TEXT NOT NULL,
    at_op_seq INTEGER NOT NULL,
    FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
);
