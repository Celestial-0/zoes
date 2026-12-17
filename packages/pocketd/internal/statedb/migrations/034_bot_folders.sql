ALTER TABLE bots ADD COLUMN tickets INTEGER NOT NULL DEFAULT 0;

-- A group is a folder: a bot sits in one, the first it was in.
DELETE FROM group_members WHERE group_id <> (
  SELECT m.group_id FROM group_members m JOIN bot_groups g ON g.id = m.group_id
  WHERE m.bot_id = group_members.bot_id ORDER BY g.position LIMIT 1
);
DROP INDEX group_members_bot;
CREATE UNIQUE INDEX group_members_bot ON group_members (bot_id);
