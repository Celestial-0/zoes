-- The github.com repository ("owner/name") a run acting as the bots' App was launched for, recorded at its first
-- launch (a worker takes its parent's). Its App token covers only this one, whatever its origin names later
-- (decision 7). '' = none recorded: no App token.
ALTER TABLE bot_runs ADD COLUMN repo TEXT NOT NULL DEFAULT '';
