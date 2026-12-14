-- What the owner's message item_id of session agent_id replies to, with the quoted snippet.
CREATE TABLE bot_replies (
	agent_id    TEXT NOT NULL,
	item_id     TEXT NOT NULL,
	to_agent_id TEXT NOT NULL,
	to_item_id  TEXT NOT NULL,
	snippet     TEXT NOT NULL DEFAULT '',
	PRIMARY KEY (agent_id, item_id)
);
