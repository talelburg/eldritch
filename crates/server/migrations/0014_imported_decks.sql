-- A pick can be made by importing a deck from arkham.build (#1728). Its
-- imported deck is stored on the campaign's investigator, beside the default
-- deck's weakness choice, which an imported pick keeps as 'random'. Nothing
-- stored changes: an investigator stored before this has no imported deck,
-- and plays its default deck.
--
-- `decklist` is the deck's cards, JSON of each card code (a reprint's mapped
-- to the card it reprints) with its count; NULL for a default deck, and with
-- it every other column below but `notes` and `warnings`. Read it in Rust.
-- `taboo` is the taboo list the deck was built on, or NULL for none. `link` is
-- the arkham.build link it was fetched from, NULL for pasted JSON.
-- `deck_name` is its name there. `notes` and `warnings` are JSON arrays of
-- what the import says beside the deck, each empty until #1729 fills them.

ALTER TABLE campaign_investigators ADD COLUMN decklist TEXT;
ALTER TABLE campaign_investigators ADD COLUMN taboo INTEGER;
ALTER TABLE campaign_investigators ADD COLUMN link TEXT;
ALTER TABLE campaign_investigators ADD COLUMN deck_name TEXT;
ALTER TABLE campaign_investigators ADD COLUMN notes TEXT NOT NULL DEFAULT '[]';
ALTER TABLE campaign_investigators ADD COLUMN warnings TEXT NOT NULL DEFAULT '[]';
