-- Groups have no lead (Orca alignment, decision 4) and bots no longer propose groups (decision 5).
-- SQLite can't drop lead_bot, a foreign key, so bot_groups is rebuilt. Dropping the old table cascades to
-- group_members, so its rows are kept aside and put back.
CREATE TEMP TABLE group_members_kept AS SELECT group_id, bot_id, position FROM group_members;

CREATE TABLE bot_groups_new (
	id              TEXT PRIMARY KEY,                  -- 'team-…' kept for migrated Teams; new: "grp_" + 16 base32
	name            TEXT NOT NULL,
	project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE, -- NULL = none; a Team still goes with its project
	template        TEXT NOT NULL DEFAULT '',
	github_identity TEXT NOT NULL DEFAULT 'app',       -- 'app' | 'owner'
	folder          TEXT NOT NULL,                     -- relative to state/, e.g. 'teams/team-abc'
	pm              TEXT NOT NULL DEFAULT '',          -- compat: the PM bot's current agent, for team.list
	terminal        TEXT NOT NULL DEFAULT '',          -- compat: the PM bot's current terminal, for team.list
	created_at      INTEGER NOT NULL,
	position        INTEGER NOT NULL
);
INSERT INTO bot_groups_new (id, name, project_id, template, github_identity, folder, pm, terminal, created_at, position)
	SELECT id, name, project_id, template, github_identity, folder, pm, terminal, created_at, position FROM bot_groups;
DROP TABLE bot_groups;
ALTER TABLE bot_groups_new RENAME TO bot_groups;
CREATE INDEX bot_groups_project ON bot_groups (project_id);

INSERT INTO group_members (group_id, bot_id, position) SELECT group_id, bot_id, position FROM group_members_kept;
DROP TABLE group_members_kept;

-- A proposed group can no longer be accepted, nor shown.
DELETE FROM bot_drafts WHERE kind = 'group';
