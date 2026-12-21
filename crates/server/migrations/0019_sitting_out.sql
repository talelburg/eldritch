-- Each campaign investigator sits out or plays, and records the scenario they
-- were first seated for (#1738).
--
-- `sitting_out` is 1 while the investigator sits the next scenario out: Start
-- skips them, and they keep their place in the seating. 0 is playing. A
-- killed or insane investigator isn't playing either, but that is read from
-- the campaign record's fate, not stored here.
--
-- `first_seated_for` is the id of the scenario the first Start that seated
-- the investigator played, NULL until one has. Being set is what "used"
-- means: a used investigator sits out rather than being removed, and is
-- never added again. Start sets it for each investigator it seats that has
-- none, and nothing unsets it.
--
-- Before this, every Start seated every investigator, so each investigator of
-- a campaign with a game was seated by its first game: the backfill sets
-- that game's scenario, read from its creation inputs. Every campaign with a
-- stored result has the game it came from. `json_extract` is safe here for
-- the scenario id, a string; the inputs' u64 seed is never read this way.
--
-- Nothing is deleted.

ALTER TABLE campaign_investigators ADD COLUMN sitting_out INTEGER NOT NULL DEFAULT 0;

ALTER TABLE campaign_investigators ADD COLUMN first_seated_for TEXT;

UPDATE campaign_investigators SET first_seated_for = (
    SELECT json_extract(g.inputs, '$.scenario_id') FROM games g
    WHERE g.campaign_id = campaign_investigators.campaign_id
    ORDER BY g.created_at, g.rowid
    LIMIT 1
);
