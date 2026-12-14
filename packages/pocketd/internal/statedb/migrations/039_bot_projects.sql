-- The projects a bot works in, in order; bots.project_id stays the first of them.
CREATE TABLE bot_projects (
	bot_id     TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
	project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
	position   INTEGER NOT NULL,
	PRIMARY KEY (bot_id, project_id)
);
INSERT INTO bot_projects (bot_id, project_id, position) SELECT id, project_id, 0 FROM bots WHERE project_id IS NOT NULL;
