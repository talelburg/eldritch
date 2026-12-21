-- A campaign stores the answers to its last finished scenario's offers
-- (#1740): The Gathering's Lita Chantler, accepted for an investigator or
-- declined.
--
-- `offer_answers` is JSON of the answers, keyed to the game whose scenario
-- result made the offers, each answer by the offer's position among the
-- result's offers, with whether a Start has applied them. NULL until an offer
-- is answered. The page asks a result's offers only while the stored answers
-- are another game's, or this game's and not applied. Start writes the
-- accepted cards into the campaign record and marks the answers applied, in
-- the transaction that creates its game, rather than clearing them, so a
-- game abandoned after that Start never asks them again or grants a card
-- twice. It is read in the format `record_format` names, as `record` is.
--
-- Nothing is deleted.

ALTER TABLE campaigns ADD COLUMN offer_answers TEXT;
