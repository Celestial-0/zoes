-- Bots: a row per bot; its folder is state/bots/<id>/ (SOUL.md, MEMORY.md, memory/, skills/).
CREATE TABLE bots (
	id               TEXT PRIMARY KEY,                 -- "bot_" + 16 base32 chars
	name             TEXT NOT NULL,                    -- unique per host, case-insensitive
	host             TEXT NOT NULL DEFAULT '',         -- '' = this host
	project_id       TEXT REFERENCES projects(id) ON DELETE SET NULL, -- default project; NULL = none
	template         TEXT NOT NULL DEFAULT '',         -- provenance only: the template's id
	template_key     TEXT NOT NULL DEFAULT '',         -- member key in that template, e.g. 'pm'; summary.bot.role
	model            TEXT,                             -- NULL = host default (decision 27)
	effort           TEXT NOT NULL DEFAULT '',
	tools            TEXT,                             -- JSON list of built-in tools; NULL = all
	disallowed_tools TEXT NOT NULL DEFAULT '[]',       -- JSON list of rules, e.g. "Bash(git push *)"
	access           TEXT NOT NULL DEFAULT 'ask',      -- ask | edits | auto | full (proto.Accesses minus settings)
	github_identity  TEXT,                             -- 'app' | 'owner'; NULL = inherit from the group
	askers           TEXT NOT NULL DEFAULT '[]',
	avatar           TEXT NOT NULL DEFAULT '',
	paused           INTEGER NOT NULL DEFAULT 0,
	first_run        INTEGER NOT NULL DEFAULT 1,
	terminal         TEXT NOT NULL DEFAULT '',         -- home chat terminal
	look_around      TEXT NOT NULL DEFAULT '',
	tidy_up          TEXT NOT NULL DEFAULT '',
	created_at       INTEGER NOT NULL,
	position         INTEGER NOT NULL
);
CREATE UNIQUE INDEX bots_name ON bots (host, name COLLATE NOCASE);

CREATE TABLE bot_groups (
	id              TEXT PRIMARY KEY,                  -- 'team-…' kept for migrated Teams; new: "grp_" + 16 base32
	name            TEXT NOT NULL,
	project_id      TEXT REFERENCES projects(id) ON DELETE CASCADE, -- NULL = none; a Team still goes with its project
	template        TEXT NOT NULL DEFAULT '',
	lead_bot        TEXT REFERENCES bots(id) ON DELETE SET NULL,
	github_identity TEXT NOT NULL DEFAULT 'app',       -- 'app' | 'owner'
	folder          TEXT NOT NULL,                     -- relative to state/, e.g. 'teams/team-abc'
	pm              TEXT NOT NULL DEFAULT '',          -- compat: the lead's current agent, for team.list
	terminal        TEXT NOT NULL DEFAULT '',          -- compat: the lead's current terminal, for team.list
	created_at      INTEGER NOT NULL,
	position        INTEGER NOT NULL
);
CREATE INDEX bot_groups_project ON bot_groups (project_id);
INSERT INTO bot_groups (id, name, project_id, template, folder, pm, terminal, created_at, position)
	SELECT id, 'Team', project_id, kind, 'teams/' || id, pm, terminal, created_at, position FROM teams;
-- teams stays as a frozen 0.1.81 copy, so a pocketd rolled back to main still starts; nothing new reads or writes it.

CREATE TABLE group_members (
	group_id TEXT NOT NULL REFERENCES bot_groups(id) ON DELETE CASCADE,
	bot_id   TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	position INTEGER NOT NULL,
	PRIMARY KEY (group_id, bot_id)
);
CREATE INDEX group_members_bot ON group_members (bot_id);

-- One row per bot run or worker. No FK to bots: a run outlives its bot, and the guard then fails closed.
CREATE TABLE bot_runs (
	id                TEXT PRIMARY KEY,                -- "run_" + 26 base32 chars = 128 bits from crypto/rand
	bot_id            TEXT NOT NULL,
	kind              TEXT NOT NULL,                   -- chat | delegated | worker | automation
	parent_run        TEXT NOT NULL DEFAULT '',        -- '' for a chain root
	chain_root        TEXT NOT NULL,                   -- = id for a root
	chain             TEXT NOT NULL DEFAULT '[]',      -- JSON bot ids root..this bot; a worker adds none
	depth             INTEGER NOT NULL DEFAULT 0,      -- hops below the root; a worker keeps its bot run's depth
	group_id          TEXT NOT NULL DEFAULT '',        -- the group the job came through
	identity          TEXT NOT NULL,                   -- 'app' | 'owner', resolved at creation
	effective_mode    TEXT NOT NULL,                   -- ask | edits | auto | full (decision 4)
	approver          TEXT NOT NULL,                   -- the human who approves; copied down the chain (decision 5)
	project_id        TEXT NOT NULL DEFAULT '',
	automation        TEXT NOT NULL DEFAULT '',        -- automation id for kind automation
	tools             TEXT,                            -- JSON; NULL = the bot's; a delegation may only narrow
	session_id        TEXT NOT NULL,                   -- claude session id pocketd chose (UUID v4)
	claude_pid        INTEGER NOT NULL DEFAULT 0,      -- 0 = not bound yet: every tool call is denied
	claude_started_at INTEGER NOT NULL DEFAULT 0,      -- that process's start time, unix ms
	terminal          TEXT NOT NULL DEFAULT '',
	agent             TEXT NOT NULL DEFAULT '',        -- current agent id; updated on restore
	created_at        INTEGER NOT NULL
);
CREATE INDEX bot_runs_agent ON bot_runs (agent);
CREATE INDEX bot_runs_terminal ON bot_runs (terminal);

ALTER TABLE automations ADD COLUMN bot_id         TEXT NOT NULL DEFAULT '';
ALTER TABLE automations ADD COLUMN created_by_bot TEXT NOT NULL DEFAULT '';
ALTER TABLE automations ADD COLUMN enabled_by     TEXT NOT NULL DEFAULT '';
ALTER TABLE automations ADD COLUMN enabled_at     INTEGER NOT NULL DEFAULT 0;
-- Rows from before this migration count as enabled by the host owner (decision 5).
UPDATE automations SET enabled_by = 'owner' WHERE enabled = 1;
