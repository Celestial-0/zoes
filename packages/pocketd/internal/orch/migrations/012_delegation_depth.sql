-- How many hand-offs deep a task is (recorded, never capped); 0 for rows from before it was kept.
ALTER TABLE delegations ADD COLUMN depth INTEGER NOT NULL DEFAULT 0;
