-- Zoes Design: folders, designs, their append-only revisions, and the chat calls designs were saved from.
-- Ids are UUIDv7, so they stay unique when libraries from several machines meet. A design with no folder is
-- Unfiled; one whose project was removed keeps its content, with no project.
CREATE TABLE design_folders (
	id         TEXT PRIMARY KEY,
	name       TEXT NOT NULL,
	name_key   TEXT NOT NULL UNIQUE,
	created_at INTEGER NOT NULL
);

CREATE TABLE designs (
	id             TEXT PRIMARY KEY,
	project_id     TEXT REFERENCES projects (id) ON DELETE SET NULL,
	folder_id      TEXT REFERENCES design_folders (id) ON DELETE SET NULL,
	origin_host_id TEXT NOT NULL,
	title          TEXT NOT NULL,
	content_rev    INTEGER NOT NULL,
	created_at     INTEGER NOT NULL,
	updated_at     INTEGER NOT NULL
);
CREATE INDEX designs_project ON designs (project_id);
CREATE INDEX designs_folder ON designs (folder_id);
CREATE INDEX designs_recent ON designs (updated_at DESC, id);

-- html is NULL once pruned; the row stays.
CREATE TABLE design_revisions (
	id          TEXT PRIMARY KEY,
	design_id   TEXT NOT NULL REFERENCES designs (id),
	rev         INTEGER NOT NULL,
	parent_rev  INTEGER,
	author_kind TEXT NOT NULL CHECK (author_kind IN ('user', 'agent')),
	author_ref  TEXT NOT NULL,
	host_id     TEXT NOT NULL,
	created_at  INTEGER NOT NULL,
	html        TEXT,
	UNIQUE (design_id, rev)
);

CREATE TRIGGER design_revisions_keep_history BEFORE UPDATE ON design_revisions
WHEN new.id IS NOT old.id OR new.design_id IS NOT old.design_id OR new.rev IS NOT old.rev OR new.parent_rev IS NOT old.parent_rev
	OR new.author_kind IS NOT old.author_kind OR new.author_ref IS NOT old.author_ref OR new.host_id IS NOT old.host_id
	OR new.created_at IS NOT old.created_at OR new.html IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'design revisions are append-only');
END;

CREATE TRIGGER design_revisions_never_deleted BEFORE DELETE ON design_revisions
BEGIN
	SELECT RAISE(ABORT, 'design revisions are append-only');
END;

CREATE TABLE design_origins (
	agent_id  TEXT NOT NULL,
	call_id   TEXT NOT NULL,
	design_id TEXT NOT NULL REFERENCES designs (id),
	rev       INTEGER NOT NULL,
	PRIMARY KEY (agent_id, call_id)
);
CREATE INDEX design_origins_design ON design_origins (design_id, rev);

-- design.catalogVersion in meta is absent until the design store first opens, and reads as 1.
-- Removing a project sets its designs' project_id to NULL, which no store sees; the catalog version moves with it.
CREATE TRIGGER designs_project_removed AFTER UPDATE OF project_id ON designs
WHEN new.project_id IS NULL AND old.project_id IS NOT NULL
BEGIN
	INSERT INTO meta (key, value) VALUES ('design.catalogVersion', '2')
	ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + 1;
END;
