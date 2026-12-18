-- A goal is one request an owner made of a bot, followed across the workers and hand-offs it takes until it is met:
-- its criteria with each check against them, the retries it allows and those started, and who answers for it.
CREATE TABLE goals (
	id         TEXT PRIMARY KEY,
	session_id TEXT NOT NULL,
	owner      TEXT NOT NULL DEFAULT '',
	text       TEXT NOT NULL,
	criteria   TEXT NOT NULL DEFAULT '[]',
	retries    INTEGER NOT NULL DEFAULT 0,
	attempts   TEXT NOT NULL DEFAULT '[]',
	blocker    TEXT NOT NULL DEFAULT '',
	needs_you  TEXT NOT NULL DEFAULT '',
	next       TEXT NOT NULL DEFAULT '',
	state      TEXT NOT NULL DEFAULT 'open',
	edits      INTEGER NOT NULL DEFAULT 0,
	history    TEXT NOT NULL DEFAULT '[]',
	created_at INTEGER NOT NULL,
	updated_at INTEGER NOT NULL
);
ALTER TABLE delegations ADD COLUMN goal_id TEXT NOT NULL DEFAULT '';
CREATE INDEX delegations_goal ON delegations (goal_id) WHERE goal_id != '';
