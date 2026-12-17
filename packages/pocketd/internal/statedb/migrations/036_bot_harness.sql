-- The harness a bot runs on ('' = claude) and those its workers may run on (JSON list; NULL = its own).
ALTER TABLE bots ADD COLUMN agent TEXT NOT NULL DEFAULT '';
ALTER TABLE bots ADD COLUMN workers TEXT;
