-- The bot whose Home chat a session is, by bots.id; '' for any other. Retention keeps such a session: its history is the bot's.
ALTER TABLE sessions ADD COLUMN bot_id TEXT NOT NULL DEFAULT '';
CREATE INDEX sessions_bot ON sessions (bot_id, created_at) WHERE bot_id != '';
