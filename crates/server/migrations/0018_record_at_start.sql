-- Each scenario result keeps the campaign record as it stood at its game's
-- Start, beside the record the game left, so the campaign page can say what
-- happened in the scenario by comparing the two. Comparing a result with the
-- one before it would credit the scenario with what changed between them:
-- an offer accepted at Start, an upgrade, an interlude.
--
-- `record_at_start` is JSON of the record the game was created with, only the
-- investigators who played it, in the format `format_version` names, as
-- `record` is. A result stored before this migration takes it from its
-- game's creation inputs, where the game is in the stored-game format whose
-- inputs carry one (`games.format_version` 4). A row whose game doesn't is
-- left NULL, and read as compared with an empty record. 0013 warns off
-- json_extract on the inputs for the u64 seed in them, which SQLite reads past
-- i64 as a REAL; the record holds only small integers, and its path never
-- touches the seed.

ALTER TABLE scenario_results ADD COLUMN record_at_start TEXT;

UPDATE scenario_results
SET record_at_start = (
    SELECT json_extract(games.inputs, '$.campaign_record')
    FROM games
    WHERE games.game_id = scenario_results.game_id
      AND games.format_version = 4
      AND json_valid(games.inputs)
      AND json_type(games.inputs, '$.campaign_record') = 'object'
);
