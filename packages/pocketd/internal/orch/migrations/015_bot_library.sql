-- What each bot's chat holds that its Library lists: images, links, files and pins, one row each. session_id is a Home
-- chat; sessions.library says its items from before this table are in.
CREATE TABLE bot_library (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	session_id TEXT NOT NULL,
	item_id TEXT NOT NULL,
	kind TEXT NOT NULL,
	title TEXT NOT NULL,
	url TEXT NOT NULL DEFAULT '',
	file_id TEXT NOT NULL DEFAULT '',
	at INTEGER NOT NULL
);
CREATE INDEX bot_library_at ON bot_library (session_id, at, id);
CREATE INDEX bot_library_item ON bot_library (session_id, item_id);
CREATE TRIGGER bot_library_gone AFTER DELETE ON items BEGIN
	DELETE FROM bot_library WHERE session_id = old.session_id AND item_id = old.item_id;
END;
ALTER TABLE sessions ADD COLUMN library INTEGER NOT NULL DEFAULT 0;
