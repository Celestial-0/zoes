-- bot_wakes is a JSON list of the bots whose hand-offs this bot takes: from, about, answerWithinHours, enabled.
ALTER TABLE bots ADD COLUMN bot_wakes TEXT NOT NULL DEFAULT '[]';
