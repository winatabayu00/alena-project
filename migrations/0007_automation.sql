CREATE TABLE automation_rules (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    trigger_event TEXT NOT NULL, action_json TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 0,
    -- Events up to this sequence are already handled, so a rule never replays history.
    cursor INTEGER NOT NULL, last_error TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
