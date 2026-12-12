-- The last item of a bot's chat its owner read: seq of session agent.
CREATE TABLE bot_reads (
  bot_id TEXT PRIMARY KEY REFERENCES bots (id) ON DELETE CASCADE,
  agent TEXT NOT NULL,
  seq INTEGER NOT NULL
);
