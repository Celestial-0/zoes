-- A nightly tidy-up is one group of history rows: tidy_id is the group, '' for a change of its own. bot_memory_tidies
-- keeps what the group did (JSON of the merged lines and the archived ones) to show as one entry.
ALTER TABLE bot_memory_history ADD COLUMN tidy_id TEXT NOT NULL DEFAULT '';
CREATE INDEX bot_memory_history_tidy ON bot_memory_history (tidy_id) WHERE tidy_id != '';
CREATE TABLE bot_memory_tidies (
	id     TEXT PRIMARY KEY,
	bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	detail TEXT NOT NULL
);

-- The last night each bot's tidy-up was asked for: 'open' once the tidy-up may be applied, 'asked' once its turn is
-- known to be sent, 'done' once it has been applied or there was nothing to ask. at is unix ms of the latest change among the facts it was offered, and offered those facts' ids
-- (JSON): the only ones the tidy-up may touch.
CREATE TABLE bot_tidy_nights (
	bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
	night  TEXT NOT NULL,
	state  TEXT NOT NULL,
	at     INTEGER NOT NULL,
	offered TEXT NOT NULL DEFAULT '[]'
);
