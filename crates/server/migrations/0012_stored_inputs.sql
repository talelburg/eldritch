-- A game's creation inputs are stored as one JSON value, which a load hands
-- back to the engine unread (ADR 0022), so a new input needs no new column.
--
-- Started games are not converted: each is deleted, with its actions, its
-- assignment and its members. Lobbies that haven't started keep their picks
-- and their members. Rows go before the rows they reference, since the
-- foreign keys are enforced.

DELETE FROM game_members WHERE game_id IN (SELECT game_id FROM games);
DELETE FROM actions;
DELETE FROM game_assignments;
DROP TABLE games;

CREATE TABLE games (
    game_id           TEXT PRIMARY KEY,
    -- Bumped whenever the shape of the creation inputs or of a log entry
    -- changes. Only the current version loads.
    format_version    INTEGER NOT NULL,
    -- protocol::build_id() of the build that created the game. Diagnostic
    -- only: a build mismatch alone never refuses a load.
    created_build     TEXT NOT NULL,
    creator           INTEGER NOT NULL REFERENCES accounts (account_id),
    -- JSON of the creation inputs. Read it in Rust, never with json_extract:
    -- the seed in it is a u64, and SQLite gives one past i64 as a REAL.
    inputs            TEXT NOT NULL,
    -- The setup fingerprint's two parts, each JSON of card codes and counts:
    -- what Start decided, and what the scenario's setup decided, which the
    -- answer that finishes setup stores. NULL until then.
    start_fingerprint TEXT NOT NULL,
    setup_fingerprint TEXT,
    created_at        INTEGER NOT NULL -- unix millis
);
