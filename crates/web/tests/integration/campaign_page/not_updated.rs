//! The reminder on the row of a living investigator who earned experience in
//! the last finished scenario and whose deck wasn't updated since.
//!
//! In The Gathering, Tal's Roland earned 4 experience and Sam's Daisy none.

use game_core::state::{EarnedExperience, InvestigatorFate};
use protocol::campaign_page::CampaignPageView;
use wasm_bindgen_test::*;

use super::mount_page;
use super::ready::start_disabled;
use super::what_happened::after_the_gathering_with;
use crate::common::YOU;
use crate::lobby::{texts, SAM};

/// The reminder on any row.
const REMINDERS: &str = ".seating-position .position-not-updated";
/// The reminder on Roland's row, the first.
const ROLANDS: &str = ".seating-position:nth-child(1) .position-not-updated";

/// Both alive after The Gathering, neither updated since.
fn after_the_gathering() -> CampaignPageView {
    after_the_gathering_with(InvestigatorFate::Alive)
}

#[wasm_bindgen_test]
async fn every_member_is_reminded_of_a_deck_not_updated_and_start_stays_enabled() {
    for you in [YOU, SAM] {
        let handle = mount_page(after_the_gathering(), you, false).await;

        assert_eq!(
            texts(&handle, ROLANDS),
            ["Deck not updated since The Gathering"],
            "seen by {you:?}"
        );
        assert_eq!(texts(&handle, REMINDERS).len(), 1, "Roland's alone");
        if you == YOU {
            assert!(!start_disabled(&handle), "it blocks nothing");
        }
    }
}

#[wasm_bindgen_test]
async fn a_row_with_no_experience_to_spend_or_a_deck_updated_since_shows_no_reminder() {
    let mut updated = after_the_gathering();
    updated.investigators[0].deck_updated = true;
    let mut earned_nothing = after_the_gathering();
    earned_nothing
        .what_happened
        .as_mut()
        .expect("The Gathering finished")
        .investigators[0]
        .experience = Some(EarnedExperience::default());
    let mut killed = after_the_gathering();
    killed.investigators[0].fate = InvestigatorFate::Killed;

    for (view, why) in [
        (updated, "updated"),
        (earned_nothing, "earned nothing"),
        (killed, "killed"),
    ] {
        let handle = mount_page(view, YOU, false).await;
        assert!(texts(&handle, REMINDERS).is_empty(), "{why}");
    }
}
