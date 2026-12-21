-- Each campaign investigator's ready mark (#1737): whether their holder has
-- marked them ready, their deck settled for the next scenario. 0 is unready
-- and 1 ready. Begin campaign and Start wait for every mark. An import takes
-- it back, as does a finished scenario, for every investigator of the
-- campaign. Every investigator stored before this is unready, so a campaign
-- between scenarios waits for its marks before its next Start.
--
-- Nothing is deleted.

ALTER TABLE campaign_investigators ADD COLUMN ready INTEGER NOT NULL DEFAULT 0;
