-- Non-run credentials (PM, PM bridge, assistant over MCP). Only hashes are stored.
CREATE TABLE client_grants (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('external_pm','external_pm_bridge','internal_assistant')),
    label TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE, workspaces_json TEXT NOT NULL,
    conversation_id TEXT REFERENCES conversations(id) ON DELETE RESTRICT,
    expires_at TEXT NOT NULL, revoked_at TEXT, created_at TEXT NOT NULL
);
