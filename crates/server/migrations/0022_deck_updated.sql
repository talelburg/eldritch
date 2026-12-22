-- Whether each campaign investigator's deck was updated since the last
-- finished scenario (#1754), which the campaign page's "Deck not updated
-- since" reminder reads. 0 is not updated and 1 updated. A confirmed update
-- sets it, with the deck it stores, and a finished scenario clears it for
-- every investigator of the campaign, with their ready marks. Every
-- investigator stored before this is not updated, which is true of them: a
-- deck couldn't be updated once the campaign had begun.
--
-- Nothing is deleted.

ALTER TABLE campaign_investigators ADD COLUMN deck_updated INTEGER NOT NULL DEFAULT 0;
