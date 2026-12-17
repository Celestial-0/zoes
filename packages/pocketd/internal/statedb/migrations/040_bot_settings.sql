-- When the owner pinned a bot to the top (NULL = not pinned), how its new work starts (now | ask), and the folders
-- it keeps to (JSON list of globs relative to the project; [] = anywhere).
ALTER TABLE bots ADD COLUMN pinned_at INTEGER;
ALTER TABLE bots ADD COLUMN new_work TEXT NOT NULL DEFAULT 'ask';
ALTER TABLE bots ADD COLUMN keep_to TEXT NOT NULL DEFAULT '[]';
