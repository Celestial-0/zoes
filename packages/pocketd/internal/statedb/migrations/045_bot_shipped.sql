-- What a linked host last held of a bot's folder, as the owner's pocketd knows it (JSON, path -> revision): the
-- baseline a pull compares against, kept across restarts so an owner's edit isn't taken for the host's.
ALTER TABLE bots ADD COLUMN shipped TEXT NOT NULL DEFAULT '{}';
