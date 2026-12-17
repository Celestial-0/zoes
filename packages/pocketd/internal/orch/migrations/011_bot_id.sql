-- The bot a delegated task runs as, by bots.id; '' for a worker or a task that is no bot's. Old rows keep `bot` (a role).
ALTER TABLE delegations ADD COLUMN bot_id TEXT NOT NULL DEFAULT '';
