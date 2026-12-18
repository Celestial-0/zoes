-- A fact's Project: the project id it holds in, '' for every Project its bot works in.
ALTER TABLE bot_memory ADD COLUMN project TEXT NOT NULL DEFAULT '';

-- The facts a worker's preamble quoted (JSON of id, text, project and source), so its log can show them.
ALTER TABLE bot_runs ADD COLUMN recalled TEXT NOT NULL DEFAULT '[]';

-- A bot may suggest a lesson (kind 'memory'). SQLite can't change a CHECK, so bot_drafts is rebuilt; nothing
-- references it.
CREATE TABLE bot_drafts_new (
	id           TEXT PRIMARY KEY,
	proposer_bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	kind         TEXT NOT NULL CHECK (kind IN ('bot', 'skill', 'memory')),
	body         TEXT NOT NULL,
	why          TEXT NOT NULL DEFAULT '',
	status       TEXT NOT NULL DEFAULT 'open'
	             CHECK (status IN ('open', 'accepted', 'dismissed', 'expired')),
	created_at   INTEGER NOT NULL,
	expires_at   INTEGER NOT NULL,
	closed_at    INTEGER NOT NULL DEFAULT 0,
	result       TEXT NOT NULL DEFAULT '{}'
);
INSERT INTO bot_drafts_new (id, proposer_bot, kind, body, why, status, created_at, expires_at, closed_at, result)
	SELECT id, proposer_bot, kind, body, why, status, created_at, expires_at, closed_at, result FROM bot_drafts;
DROP TABLE bot_drafts;
ALTER TABLE bot_drafts_new RENAME TO bot_drafts;
CREATE INDEX bot_drafts_status ON bot_drafts (status, expires_at);
CREATE INDEX bot_drafts_proposer ON bot_drafts (proposer_bot);
