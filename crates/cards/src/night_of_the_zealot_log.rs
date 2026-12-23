//! What the Night of the Zealot campaign can record in its campaign log.
//!
//! Each phrase is verbatim from the campaign guide
//! (`data/campaign-guides/night-of-the-zealot/`), curly apostrophe included,
//! without the italics it is set in there, and a test checks them against it
//! both ways. Here rather than in
//! `scenarios`, so that a card and a scenario name the same constant: act
//! 01146 reads *"each enemy recorded in your Campaign Log under "Cultists Who
//! Got Away,""*.

use game_core::state::{CampaignListName, CampaignNote};

/// Declare each phrase as a constant of `$kind`, and `$all` as the list of
/// them all, so that no constant can be left out of it.
macro_rules! phrases {
    (
        $(#[$all_doc:meta])+
        $all:ident: $kind:ident { $($(#[$doc:meta])+ $name:ident = $phrase:literal;)+ }
    ) => {
        $($(#[$doc])+ pub const $name: $kind = $kind::from_static($phrase);)+

        $(#[$all_doc])+
        pub const $all: &[$kind] = &[$($name),+];
    };
}

phrases! {
    /// Every note the campaign can record.
    NOTES: CampaignNote {
    /// The Gathering, Resolutions 2 and 3 and no resolution.
    HOUSE_STANDING = "your house is still standing";
    /// The Gathering, Resolution 1.
    HOUSE_BURNED = "your house has burned to the ground";
    /// The Gathering, Resolution 3 and no resolution. The Midnight Masks can
    /// cross it out.
    GHOUL_PRIEST_ALIVE = "the Ghoul Priest is still alive";
    /// The Gathering, Resolution 3.
    LITA_FORCED_TO_FIND_OTHERS = "Lita was forced to find others to help her cause";
    /// The Midnight Masks, Resolution 2.
    PAST_MIDNIGHT = "it is past midnight";
    /// The Devourer Below, no resolution.
    ARKHAM_SUCCUMBED = "Arkham succumbed to Umôrdhoth’s terrible vengeance";
    /// The Devourer Below, Resolution 1.
    RITUAL_BROKEN = "the ritual to summon Umôrdhoth was broken";
    /// The Devourer Below, Resolution 2.
    UMORDHOTH_REPELLED = "the investigators repelled Umôrdhoth";
    /// The Devourer Below, Resolution 3.
    LITA_SACRIFICED = "the investigators sacrificed Lita Chantler to Umôrdhoth";
} }

phrases! {
    /// Every named list its campaign log has.
    LISTS: CampaignListName {
    /// The cultists The Midnight Masks left in the victory display.
    CULTISTS_INTERROGATED = "Cultists We Interrogated";
    /// The cultists it left in the Cultist deck or in play.
    CULTISTS_WHO_GOT_AWAY = "Cultists Who Got Away";
} }

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    fn guide() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/campaign-guides/night-of-the-zealot")
    }

    /// Every note is the whole text the guide prints between *"record that"*
    /// and the full stop, its emphasis markers aside, and the guide asks for no
    /// other.
    #[test]
    fn the_notes_are_the_guides_record_that_lines() {
        let mut printed = BTreeSet::new();
        for entry in fs::read_dir(guide()).expect("the guide is vendored") {
            let path = entry.expect("directory entry").path();
            let page = fs::read_to_string(&path)
                .expect("a guide page is text")
                .replace('*', "");
            for (_, rest) in page
                .match_indices("record that ")
                .map(|(at, lead)| page.split_at(at + lead.len()))
            {
                let (phrase, _) = rest.split_once('.').expect("a note ends in a full stop");
                printed.insert(phrase.to_owned());
            }
        }
        let notes: BTreeSet<String> = NOTES.iter().map(|note| note.as_str().to_owned()).collect();
        assert_eq!(notes, printed);
        assert_eq!(NOTES.len(), notes.len(), "no phrase has two constants");
    }

    /// Every list is a heading under the Campaign Log sheet's *Campaign Notes*,
    /// and the sheet has no other.
    #[test]
    fn the_lists_are_the_campaign_log_sheets_headings() {
        let sheet = fs::read_to_string(guide().join("campaign_log.md")).expect("the sheet");
        let printed: Vec<&str> = sheet
            .lines()
            .filter_map(|line| line.strip_prefix("### "))
            .collect();
        let lists: Vec<&str> = LISTS.iter().map(CampaignListName::as_str).collect();
        assert_eq!(lists, printed);
    }
}
