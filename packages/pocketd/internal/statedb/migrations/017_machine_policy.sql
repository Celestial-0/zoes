CREATE TABLE machine_policy (
    machine_id TEXT PRIMARY KEY,
    agents_from_others TEXT NOT NULL DEFAULT 'ask' CHECK (agents_from_others IN ('ask', 'run', 'nothing')),
    allowed_by TEXT NOT NULL DEFAULT 'upgrade',
    highest_access TEXT NOT NULL DEFAULT 'ask' CHECK (highest_access IN ('ask', 'edits', 'auto', 'full'))
);
INSERT INTO machine_policy(machine_id) SELECT id FROM hosts;
INSERT INTO machine_policy(machine_id, agents_from_others) VALUES ('', 'nothing');

CREATE TABLE machine_grants (
    machine_id TEXT NOT NULL REFERENCES machine_policy(machine_id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    allowed_by TEXT NOT NULL,
    PRIMARY KEY(machine_id, project_id)
);

CREATE TRIGGER hosts_policy_added AFTER INSERT ON hosts BEGIN
    INSERT OR IGNORE INTO machine_policy(machine_id) VALUES (NEW.id);
END;
CREATE TRIGGER hosts_policy_removed AFTER DELETE ON hosts BEGIN
    DELETE FROM machine_policy WHERE machine_id = OLD.id;
END;
