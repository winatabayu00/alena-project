CREATE TABLE task_templates (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, title TEXT NOT NULL, priority TEXT NOT NULL,
    subtasks_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL
);
