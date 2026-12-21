-- What a finished scenario leaves, one row per finished game (ADR 0027),
-- written in the transaction of the answer that finished it. It is kept for
-- good, and read without its game: a result stays readable after its game's
-- rows no longer load, so it is a table of its own, not a column on `games`.
--
-- `scenario` is the scenario's id. `ending` is JSON of how it ended, its
-- resolution or "no resolution". `record` is JSON of the campaign record the
-- game left, before it was merged back into the campaign's: only the
-- investigators who played it. `result` is JSON of the scenario result, each
-- investigator's experience lines and total and the cards offered, keyed by
-- investigator card code. All three are read in Rust, in the format
-- `format_version` names, which is the campaign record's (`record_format`): a
-- row in any other version leaves its campaign unresumable. `finished_at` is
-- unix millis, and `result_id` orders results finished in the same
-- millisecond. A game finishes once, so it has at most one row.

CREATE TABLE scenario_results (
    result_id      INTEGER PRIMARY KEY,
    game_id        TEXT NOT NULL UNIQUE REFERENCES games (game_id),
    campaign_id    TEXT NOT NULL REFERENCES campaigns (campaign_id),
    scenario       TEXT NOT NULL,
    ending         TEXT NOT NULL,
    record         TEXT NOT NULL,
    result         TEXT NOT NULL,
    format_version INTEGER NOT NULL,
    finished_at    INTEGER NOT NULL
);
