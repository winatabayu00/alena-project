-- Owner-reviewed dispatch previews. A proposal never sends anything.
CREATE TABLE dispatch_proposals (
    id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    agent_session_id TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE RESTRICT,
    prompt TEXT NOT NULL, task_version INTEGER NOT NULL, created_by TEXT NOT NULL,
    created_at TEXT NOT NULL, expires_at TEXT NOT NULL, used_at TEXT
);
ALTER TABLE task_runs ADD COLUMN failure_reason TEXT;
