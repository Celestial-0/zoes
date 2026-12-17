-- A bot files code work as Board tickets. A ticket keeps who filed it, under the name they had, so a deleted bot's
-- tickets still say who.
ALTER TABLE tickets ADD COLUMN filed_by TEXT NOT NULL DEFAULT '';       -- bot id; '' = the owner
ALTER TABLE tickets ADD COLUMN filed_by_name TEXT NOT NULL DEFAULT '';
ALTER TABLE tickets ADD COLUMN filed_run_at INTEGER NOT NULL DEFAULT 0; -- unix ms the filing run started

ALTER TABLE bots ADD COLUMN code_work TEXT NOT NULL DEFAULT 'todo';     -- 'never' | 'todo' | 'queued'
ALTER TABLE bots ADD COLUMN open_at_once INTEGER NOT NULL DEFAULT 3;
