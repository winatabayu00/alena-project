-- Plans of the built-in assistant that the owner sent to Claude from the phone, one row per plan. The
-- phone may follow and stop only these chats.
CREATE TABLE phone_work (
    message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL, phone_device TEXT NOT NULL,
    chat_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE, created_at TEXT NOT NULL
);
CREATE INDEX phone_work_conversation ON phone_work(conversation_id, created_at);
