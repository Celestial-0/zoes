-- bot_ticket_wakes holds the change (botwake.Mark) each ticket last woke its bot for, so one made while pocketd was down still wakes
-- it once. Tickets that changed before it existed count as told, so the first start wakes no bot for old news.
ALTER TABLE bots ADD COLUMN ticket_quiet TEXT NOT NULL DEFAULT '[]';
CREATE TABLE bot_ticket_wakes (ticket_id TEXT PRIMARY KEY, told TEXT NOT NULL);
INSERT INTO bot_ticket_wakes (ticket_id, told)
SELECT id, CASE WHEN state = 'closed' THEN closed_why || ':' || closed_at ELSE 'failed:' || agent_id END FROM tickets
WHERE filed_by != '' AND (state = 'closed' AND closed_why IN ('merged', 'closed') OR state = 'live' AND status = 'failed');
