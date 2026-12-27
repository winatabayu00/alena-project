-- Small owner data behind the widget's Tools menu: links, targets and colour palettes.
CREATE TABLE tool_items (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('link','kpi','palette')),
    workspace_id TEXT REFERENCES workspaces(id) ON DELETE CASCADE,
    data_json TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
