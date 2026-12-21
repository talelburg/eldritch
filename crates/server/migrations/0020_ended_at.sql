-- A campaign its players ended (#1742).
--
-- `ended_at` is when the creator pressed End campaign, in unix millis, and
-- NULL until then. Set means the players ended it, and nothing else is stored
-- about how it ended. A campaign nobody at all can play has ended too, but
-- that is worked out whenever the campaign is read, not stored here. An ended
-- campaign takes no command.
ALTER TABLE campaigns ADD COLUMN ended_at INTEGER;
