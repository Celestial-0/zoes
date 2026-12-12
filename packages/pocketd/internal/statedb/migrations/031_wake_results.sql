-- results_to is where a bot's wake reports: '' or 'new' a new chat each time, 'home' the bot's Home chat. only_when_found
-- keeps a run that found nothing out of the chat. quiet marks a run that found nothing.
ALTER TABLE automations ADD COLUMN results_to TEXT NOT NULL DEFAULT '';
ALTER TABLE automations ADD COLUMN only_when_found INTEGER NOT NULL DEFAULT 0;
ALTER TABLE runs ADD COLUMN quiet INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN ticket_only_found INTEGER NOT NULL DEFAULT 0;
