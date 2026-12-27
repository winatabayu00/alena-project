-- What the assistant did while answering one owner message, for the owner to follow.
ALTER TABLE messages ADD COLUMN steps_json TEXT NOT NULL DEFAULT '[]';
