-- A deck on a taboo list plays by it (#1778), so no deck is warned that its
-- list isn't applied, and the build no longer reads that warning. It is taken
-- out of each investigator's `warnings`, and every other warning stays, in
-- order. Left in, it would keep the campaign's row from being read, which
-- fails the home page for every member of the campaign.
--
-- `taboo` stays, so a deck imported before this is seated by its list at the
-- next Start.
--
-- Nothing else is changed.

UPDATE campaign_investigators
SET warnings = (
    SELECT json_group_array(json(kept.value))
    FROM (
        SELECT value
        FROM json_each(campaign_investigators.warnings)
        WHERE json_extract(value, '$.warning') IS NOT 'taboo_not_applied'
        ORDER BY key
    ) AS kept
)
WHERE warnings LIKE '%taboo_not_applied%' AND json_valid(warnings);
