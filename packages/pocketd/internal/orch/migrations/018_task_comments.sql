-- A comment the owner or the bot left on a task, kept with the task's store and dropped with it.
CREATE TABLE task_comments (
	task_id     TEXT NOT NULL,
	id          TEXT NOT NULL,
	author_kind TEXT NOT NULL CHECK (author_kind IN ('owner', 'bot')),
	author_id   TEXT NOT NULL,
	body        TEXT NOT NULL,
	created_at  INTEGER NOT NULL,
	PRIMARY KEY (task_id, id)
);
CREATE INDEX task_comments_page ON task_comments (task_id, created_at DESC, id DESC);
