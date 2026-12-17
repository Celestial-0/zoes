-- ticket_handoffs is the bot each To do or Queued ticket was handed to, and when: only that bot may start it with its own prompt.
CREATE TABLE ticket_handoffs (ticket_id TEXT PRIMARY KEY, bot_id TEXT NOT NULL, at INTEGER NOT NULL);
