-- Owner-visible facts the internal assistant may use. Nothing is added without the owner.
CREATE TABLE memory_facts (
    id TEXT PRIMARY KEY, workspace_id TEXT REFERENCES workspaces(id) ON DELETE CASCADE,
    content TEXT NOT NULL CHECK(length(content) BETWEEN 1 AND 500),
    source TEXT NOT NULL, created_at TEXT NOT NULL
);
