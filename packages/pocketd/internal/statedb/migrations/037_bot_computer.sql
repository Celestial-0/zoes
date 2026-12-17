-- The linked host a bot runs on ('' = this computer), and its Home chat there (a tagged session id, '' for none).
ALTER TABLE bots ADD COLUMN runs_on TEXT NOT NULL DEFAULT '';
ALTER TABLE bots ADD COLUMN remote_home TEXT NOT NULL DEFAULT '';
