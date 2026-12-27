CREATE TABLE task_comments (
    id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    -- Actor kind, so the screen can tell the owner's words from an agent's.
    author TEXT NOT NULL,
    body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 4000),
    created_at TEXT NOT NULL
);
CREATE INDEX ix_task_comments_task ON task_comments(task_id, created_at);
