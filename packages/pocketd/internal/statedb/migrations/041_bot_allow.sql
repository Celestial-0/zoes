-- The commands a bot runs without asking: the command text, with an optional trailing *.
CREATE TABLE bot_allow (
	bot_id   TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
	rule     TEXT NOT NULL,
	added_at INTEGER NOT NULL,
	PRIMARY KEY (bot_id, rule)
);
