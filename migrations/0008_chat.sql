-- Claude chats run by Alena. Tool output is not stored, only a line per call.
CREATE TABLE chat_sessions (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    title TEXT NOT NULL, claude_session_id TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE chat_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT, chat_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('user','assistant','tool','note')), body TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE INDEX chat_items_chat ON chat_items(chat_id, id);
-- The owner trusted this folder for chats. A moved project asks again.
CREATE TABLE chat_trust (
    workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    folder TEXT NOT NULL, trusted_at TEXT NOT NULL
);
