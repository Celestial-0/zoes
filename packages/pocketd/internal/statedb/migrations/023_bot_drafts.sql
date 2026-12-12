-- Generic bots, Phase 1: what bots propose and the owner approves, a bot's connectors, and the template index
-- (decisions 19, 20, 21, 25). Times are unix ms.

-- A proposal waiting for the owner: a bot or a group (propose_bot, propose_group) or a skill for the proposer itself
-- (propose_skill). body is the draft as JSON (proto.BotDraft, proto.GroupDraft or proto.SkillDraft) and never holds
-- a secret; a skill draft lives only here, never under a bot folder, and no tool returns its body to a bot.
CREATE TABLE bot_drafts (
	id           TEXT PRIMARY KEY,                   -- "drf_" + 16 base32 chars
	proposer_bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	kind         TEXT NOT NULL CHECK (kind IN ('bot', 'group', 'skill')),
	body         TEXT NOT NULL,                      -- JSON, as above; draft.accept's edits replace it
	why          TEXT NOT NULL DEFAULT '',           -- the proposer's reason, shown to the owner
	status       TEXT NOT NULL DEFAULT 'open'
	             CHECK (status IN ('open', 'accepted', 'dismissed', 'expired')),
	created_at   INTEGER NOT NULL,
	expires_at   INTEGER NOT NULL,                   -- created_at + 14 days; an open draft past it is expired
	closed_at    INTEGER NOT NULL DEFAULT 0,         -- when it left open; 0 while open
	result       TEXT NOT NULL DEFAULT '{}'          -- JSON {"botIds": [..], "groupId": ".."}: what accept made; a skill's bot
);
CREATE INDEX bot_drafts_status ON bot_drafts (status, expires_at);
CREATE INDEX bot_drafts_proposer ON bot_drafts (proposer_bot);

-- A skill the owner approved: launch links state/bots/<bot>/skills/<name>/ into a run only while its SKILL.md still
-- hashes to sha256 (decision 20). A row whose file changed shows as "changed, approve again".
CREATE TABLE bot_skills (
	bot_id      TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	name        TEXT NOT NULL,                       -- folder under skills/; proto.ValidSkillName
	sha256      TEXT NOT NULL,                       -- hex of SKILL.md as approved
	approved_at INTEGER NOT NULL,
	PRIMARY KEY (bot_id, name)
);

-- A bot's MCP servers, rendered into its runs' --mcp-config beside anywhere's own (decision 25). config is the
-- server entry with no secret in it; secrets stay in pocketd's secret store and reach the server as env at launch.
CREATE TABLE bot_connectors (
	bot_id   TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
	name     TEXT NOT NULL,                          -- the server's key in mcpServers
	config   TEXT NOT NULL,                          -- JSON
	position INTEGER NOT NULL,
	PRIMARY KEY (bot_id, name)
);

-- Templates a user saved (decision 21): each is a folder state/<path>/ holding template.json, souls and approved
-- skills, never memory, NOTES.md, drafts, secrets or sessions. Built-ins are embedded in the binary and may have no
-- row. No FK: a template outlives the group and bots it was saved from.
CREATE TABLE templates (
	id         TEXT PRIMARY KEY,                     -- "tpl_" + 16 base32 chars
	source     TEXT NOT NULL,                        -- builtin | user
	path       TEXT NOT NULL DEFAULT '',             -- relative to state/, e.g. 'templates/tpl_…'; '' for a built-in
	name       TEXT NOT NULL,
	created_at INTEGER NOT NULL
);
