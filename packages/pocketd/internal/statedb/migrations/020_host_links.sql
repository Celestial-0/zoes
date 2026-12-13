CREATE TABLE host_links (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL,
    target_id TEXT NOT NULL,
    source_name TEXT NOT NULL DEFAULT '',
    target_name TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL CHECK(role IN ('pair','in','out')),
    enabled INTEGER NOT NULL,
    last_used INTEGER NOT NULL,
    destination TEXT NOT NULL DEFAULT '',
    allowed_by TEXT NOT NULL,
    UNIQUE(source_id, target_id, role)
);

CREATE TABLE host_link_tasks (
    link_id TEXT NOT NULL REFERENCES host_links(id),
    task_id TEXT NOT NULL,
    data TEXT NOT NULL,
    PRIMARY KEY(link_id, task_id)
);
