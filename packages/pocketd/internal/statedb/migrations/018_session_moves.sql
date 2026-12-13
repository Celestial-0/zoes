CREATE TABLE session_moves (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('waiting','packing','sending','opening','moved','failed','cancelled')),
    saved TEXT NOT NULL
);
CREATE UNIQUE INDEX session_moves_active ON session_moves(agent_id) WHERE state IN ('waiting','packing','sending','opening');
CREATE TABLE session_move_guards (
    agent_id TEXT PRIMARY KEY,
    saved TEXT NOT NULL
);
