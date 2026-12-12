-- A bot's memory: facts it saved with remember, which the owner keeps, archives, edits or forgets. pocketd renders the
-- New and Kept ones into MEMORY.md in the bot's folder.
CREATE TABLE bot_memory (
	id           TEXT PRIMARY KEY,
	bot_id       TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	text         TEXT NOT NULL,
	state        TEXT NOT NULL,           -- 'new' | 'kept' | 'archived'
	source_kind  TEXT NOT NULL,           -- 'chat' | 'run' | 'ticket' | 'bot' | 'owner'
	source_label TEXT NOT NULL DEFAULT '',
	created_at   INTEGER NOT NULL,        -- unix ms
	changed_at   INTEGER NOT NULL
);
CREATE INDEX bot_memory_bot ON bot_memory (bot_id);

-- One row per change to a fact, in rowid order. fact_id is no foreign key: a forgotten fact's history stays, so it can
-- be undone. before and after are the fact as JSON, NULL where there was none.
CREATE TABLE bot_memory_history (
	id      TEXT PRIMARY KEY,
	bot_id  TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	fact_id TEXT NOT NULL,
	change  TEXT NOT NULL,                -- 'added' | 'kept' | 'archived' | 'edited' | 'forgotten'
	actor   TEXT NOT NULL,                -- 'bot' | 'owner'
	before  TEXT,
	after   TEXT,
	at      INTEGER NOT NULL
);
CREATE INDEX bot_memory_history_bot ON bot_memory_history (bot_id);
CREATE INDEX bot_memory_history_fact ON bot_memory_history (fact_id);

-- Set once pocketd has made the MEMORY.md a bot wrote itself into facts, so that file is never adopted twice.
ALTER TABLE bots ADD COLUMN memory_adopted INTEGER NOT NULL DEFAULT 0;
