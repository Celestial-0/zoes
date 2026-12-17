-- The owner's marks on a bot's chat items: a reaction (value: the emoji) or a pin (value '').
CREATE TABLE bot_marks (
	bot_id   TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
	agent_id TEXT NOT NULL,
	item_id  TEXT NOT NULL,
	kind     TEXT NOT NULL,
	value    TEXT NOT NULL DEFAULT '',
	at       INTEGER NOT NULL,
	PRIMARY KEY (bot_id, agent_id, item_id, kind, value)
);
