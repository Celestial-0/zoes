-- Whether the owner lets a bot review its Projects for next steps, and the suggestions the owner dismissed. A
-- suggestion's id names its evidence, so new evidence is a new suggestion.
ALTER TABLE bots ADD COLUMN reviews INTEGER NOT NULL DEFAULT 0;

CREATE TABLE bot_suggestion_dismissals (
	bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	id     TEXT NOT NULL,
	PRIMARY KEY (bot_id, id)
);
