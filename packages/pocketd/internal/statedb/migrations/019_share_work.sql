CREATE TABLE machine_tasks (
 machine_id TEXT PRIMARY KEY,
 agent_limit INTEGER NOT NULL CHECK(agent_limit BETWEEN 1 AND 32),
 through_mac INTEGER NOT NULL DEFAULT 0,
 allowed_by TEXT NOT NULL
);
CREATE TABLE task_placements (
 id TEXT PRIMARY KEY,
 requested TEXT NOT NULL,
 caller TEXT NOT NULL,
 machine_id TEXT,
 state TEXT NOT NULL DEFAULT 'queued',
 transfer TEXT NOT NULL DEFAULT '{}',
 ord INTEGER NOT NULL
);
