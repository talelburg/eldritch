-- A link opens a campaign, not a game (ADR 0026). The campaign is stored in
-- its own rows: which campaign it is, its creator, its members and its
-- investigators, all of which outlive Start. Start creates a game under it,
-- with an id of its own.
--
-- Nothing is converted. Every started game is deleted, with its actions and
-- its assignment, and so is every lobby, with its picks and its members.
-- Accounts and sessions stay. Rows go before the rows they reference, since
-- the foreign keys are enforced.
--
-- A game's assignment is no longer stored with it: who holds each
-- investigator is stored once, on the campaign's investigator, and a live
-- game's assignment is built from there.

DELETE FROM actions;
DROP TABLE game_assignments;
DROP TABLE games;
DROP TABLE lobby_picks;
DROP TABLE lobbies;
DROP TABLE game_members;

CREATE TABLE campaigns (
    campaign_id  TEXT PRIMARY KEY,
    -- Which campaign is played: the `id` of one the server knows, such as
    -- 'night-of-the-zealot'. A campaign naming one this build doesn't know
    -- still loads, as one that can't be resumed.
    campaign     TEXT NOT NULL,
    creator      INTEGER NOT NULL REFERENCES accounts (account_id),
    -- The lead investigator's card code: one of the campaign's investigators,
    -- or NULL in the lobby. Begin campaign sets it to the first.
    lead         TEXT,
    -- JSON of the campaign record, written at Begin campaign: NULL exactly
    -- while the campaign is in its lobby. Read it in Rust. Start copies it
    -- into the game's creation inputs.
    record       TEXT,
    -- Bumped whenever the record's shape changes, as games.format_version is
    -- for a game's inputs. A campaign whose record is another version loads
    -- as one that can't be resumed. NULL with the record.
    record_format INTEGER,
    -- The game being played, or NULL in the lobby and on the campaign page. A
    -- game is the current one from the Start that created it.
    current_game TEXT REFERENCES games (game_id),
    -- unix millis. The campaign's last activity until a game is started.
    created_at   INTEGER NOT NULL
);

-- Every account that has opened the campaign's link, in the order they joined
-- (rowid).

CREATE TABLE campaign_members (
    campaign_id TEXT NOT NULL REFERENCES campaigns (campaign_id),
    account_id  INTEGER NOT NULL REFERENCES accounts (account_id),
    PRIMARY KEY (campaign_id, account_id)
);

-- The campaign's investigators, one row each. The campaign and investigator
-- are unique together, which backstops the lobby's own "already taken"
-- refusal (Appendix III step 1: "Each player chooses a different
-- investigator"). `holder` is the member who answers for it: the one who took
-- it, until a reassignment during a game hands it to another, and this row is
-- the only place that is stored. `position` is its place in the seating, from
-- 0: in the lobby, the order the investigators were taken, which Begin
-- campaign keeps and the creator then orders. `weakness` is how its default
-- deck meets "1 random basic weakness":
-- 'fixed' (a new investigator's) or 'random'.

CREATE TABLE campaign_investigators (
    campaign_id  TEXT NOT NULL REFERENCES campaigns (campaign_id),
    investigator TEXT NOT NULL,
    holder       INTEGER NOT NULL REFERENCES accounts (account_id),
    weakness     TEXT NOT NULL DEFAULT 'fixed',
    position     INTEGER NOT NULL,
    UNIQUE (campaign_id, investigator)
);

-- A game is created at Start under its campaign, whose creator it no longer
-- stores. Otherwise as 0012 made it.

CREATE TABLE games (
    game_id           TEXT PRIMARY KEY,
    campaign_id       TEXT NOT NULL REFERENCES campaigns (campaign_id),
    -- Bumped whenever the shape of the creation inputs or of a log entry
    -- changes. Only the current version loads.
    format_version    INTEGER NOT NULL,
    -- protocol::build_id() of the build that created the game. Diagnostic
    -- only: a build mismatch alone never refuses a load.
    created_build     TEXT NOT NULL,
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
