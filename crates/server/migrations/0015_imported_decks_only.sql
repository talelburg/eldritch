-- Every pick is made by importing a deck (#1730): the default decks are gone,
-- and with them the weakness choice. Every investigator's basic weakness is
-- random, dealt at Begin campaign and kept by the campaign record.
--
-- Nothing is converted. Every campaign is deleted, with its members, its
-- investigators and its games and their actions, as 0013 deleted every game
-- and lobby. Accounts and sessions stay. Rows go before the rows they
-- reference, since the foreign keys are enforced; a campaign and its current
-- game reference each other, so the reference is cleared first.
--
-- `campaign_investigators` is made again without `weakness`, and with the
-- imported deck's `decklist` and `deck_name` required. Otherwise as 0013 and
-- 0014 made it: `decklist` is JSON of each card code (a reprint's mapped to
-- the card it reprints) with its count, read in Rust; `taboo` is the taboo
-- list the deck was built on, or NULL for none; `link` is the arkham.build
-- link it was fetched from, NULL for pasted JSON; `deck_name` is its name
-- there; and `notes` and `warnings` are JSON arrays of what the import says
-- beside the deck.

DELETE FROM actions;
UPDATE campaigns SET current_game = NULL;
DELETE FROM games;
DROP TABLE campaign_investigators;
DELETE FROM campaign_members;
DELETE FROM campaigns;

-- The campaign's investigators, one row each. The campaign and investigator
-- are unique together, which backstops the lobby's own "already taken"
-- refusal (Appendix III step 1: "Each player chooses a different
-- investigator"). `holder` is the member who answers for it: the one who
-- picked it, until a reassignment during a game hands it to another, and this
-- row is the only place that is stored. `position` is its place in the
-- seating, from 0: in the lobby, the order the investigators were picked,
-- which Begin campaign keeps and the creator then orders.

CREATE TABLE campaign_investigators (
    campaign_id  TEXT NOT NULL REFERENCES campaigns (campaign_id),
    investigator TEXT NOT NULL,
    holder       INTEGER NOT NULL REFERENCES accounts (account_id),
    position     INTEGER NOT NULL,
    decklist     TEXT NOT NULL,
    taboo        INTEGER,
    link         TEXT,
    deck_name    TEXT NOT NULL,
    notes        TEXT NOT NULL DEFAULT '[]',
    warnings     TEXT NOT NULL DEFAULT '[]',
    UNIQUE (campaign_id, investigator)
);
