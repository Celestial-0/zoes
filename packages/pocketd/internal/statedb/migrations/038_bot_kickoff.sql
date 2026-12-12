-- Where a new bot's kickoff, the hidden first turn of its Home chat, stands ('' for none), and why it failed.
ALTER TABLE bots ADD COLUMN kickoff TEXT NOT NULL DEFAULT '';
ALTER TABLE bots ADD COLUMN kickoff_error TEXT NOT NULL DEFAULT '';
