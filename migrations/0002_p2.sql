-- P2 tables; defer actual migration introduction until corresponding slice.
CREATE TABLE notes (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    title TEXT NOT NULL, body TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('note','idea')),
    converted_task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT, archived_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE focus_sessions (
    id TEXT PRIMARY KEY, task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    state TEXT NOT NULL CHECK(state IN ('running','paused','ended')),
    accumulated_ms INTEGER NOT NULL DEFAULT 0 CHECK(accumulated_ms>=0),
    started_at TEXT NOT NULL, running_since TEXT, ended_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), updated_at TEXT NOT NULL,
    CHECK(state<>'running' OR running_since IS NOT NULL)
);
CREATE UNIQUE INDEX ux_one_active_focus ON focus_sessions((1)) WHERE state IN ('running','paused');
CREATE TABLE time_blocks (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    title TEXT NOT NULL, start_at TEXT NOT NULL, end_at TEXT NOT NULL, timezone TEXT NOT NULL,
    external_calendar_ref TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    CHECK(end_at > start_at)
);

