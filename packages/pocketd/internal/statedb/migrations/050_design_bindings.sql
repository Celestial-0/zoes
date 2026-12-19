-- Zoes Design: the design an owner chose for a chat. An agent reads and writes only the design bound to it, in its
-- own project. One chat has one binding; choosing another replaces it.
CREATE TABLE design_bindings (
	agent_id  TEXT PRIMARY KEY,
	design_id TEXT NOT NULL REFERENCES designs (id)
);
