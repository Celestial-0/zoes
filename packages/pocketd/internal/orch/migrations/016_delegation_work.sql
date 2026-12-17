-- Whether a queued task waits for its owner to say Start, and what a settled worker changed
-- on its branch (all 0 when nothing, or not known).
ALTER TABLE delegations ADD COLUMN awaits_start INTEGER NOT NULL DEFAULT 0;
ALTER TABLE delegations ADD COLUMN additions INTEGER NOT NULL DEFAULT 0;
ALTER TABLE delegations ADD COLUMN deletions INTEGER NOT NULL DEFAULT 0;
ALTER TABLE delegations ADD COLUMN files INTEGER NOT NULL DEFAULT 0;
