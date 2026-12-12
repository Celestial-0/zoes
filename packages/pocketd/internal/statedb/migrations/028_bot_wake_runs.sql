-- A turn pocketd queued in a bot's Home chat because a ticket it filed changed, and how it ended, for the bot's
-- Activity. A wake an automation starts is already a row of runs, which Activity reads in place.
CREATE TABLE bot_wake_runs (
	id            TEXT PRIMARY KEY,
	bot_id        TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	ticket_id     TEXT NOT NULL,
	ticket_number INTEGER NOT NULL DEFAULT 0,
	change        TEXT NOT NULL,           -- 'merged' | 'failed' | 'closed'
	agent_id      TEXT NOT NULL,           -- the Home chat the turn went to
	started_at    INTEGER NOT NULL,        -- unix ms
	ended_at      INTEGER NOT NULL DEFAULT 0,
	outcome       TEXT NOT NULL DEFAULT '', -- '' while the turn runs | 'done' | 'quiet' | 'failed'
	summary       TEXT NOT NULL DEFAULT '', -- one line: what the bot said last, or why the turn failed
	turn_after    INTEGER NOT NULL DEFAULT 0, -- the Home chat's timeline seq before the turn, to find it again after a restart
	turn_prompt   TEXT NOT NULL DEFAULT '',
	turn_entry    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX bot_wake_runs_bot ON bot_wake_runs (bot_id, started_at);
