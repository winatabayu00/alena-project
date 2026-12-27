-- Phones paired to reach the owner's daemon over Tailscale. Only public keys are stored.
CREATE TABLE phone_devices (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, public_key TEXT NOT NULL,
    created_at TEXT NOT NULL, last_seen_at TEXT, revoked_at TEXT
);
-- The phone that sent a message. Such a message never gets the repository tools.
ALTER TABLE messages ADD COLUMN phone_device TEXT;
