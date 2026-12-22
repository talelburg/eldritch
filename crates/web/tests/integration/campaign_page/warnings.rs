//! A living investigator's row shows every member the warnings of their
//! current deck, in the lobby's words.

use game_core::state::InvestigatorFate;
use protocol::campaign_page::CampaignPageView;
use wasm_bindgen_test::*;

use super::sitting_out::{daisy_was, sat_out};
use super::{mount_page, tals_page_with, used_page, used_page_with, PICKS};
use crate::common::YOU;
use crate::lobby::notes::{warn, WARNINGS};
use crate::lobby::{texts, DAISY, SAM};

/// The warnings on Daisy's row, the first of [`PICKS`]' page.
const DAISYS: &str = ".seating-position:nth-child(1) .deck-warnings li";
/// The warnings on Roland's row, the second.
const ROLANDS: &str = ".seating-position:nth-child(2) .deck-warnings li";

/// `view` with the deck of the investigator at `position` warned of.
fn warned(mut view: CampaignPageView, position: usize) -> CampaignPageView {
    warn(&mut view.investigators[position].decklist);
    view
}

#[wasm_bindgen_test]
async fn a_living_investigators_row_shows_every_member_their_decks_warnings() {
    for (view, state) in [
        (tals_page_with(&PICKS), "not used yet"),
        (used_page(), "playing"),
        (sat_out(SAM, DAISY), "sitting out"),
    ] {
        for you in [SAM, YOU] {
            let handle = mount_page(warned(view.clone(), 0), you, false).await;
            assert_eq!(texts(&handle, DAISYS), WARNINGS, "{state}, seen by {you:?}");
        }
    }
}

#[wasm_bindgen_test]
async fn a_row_whose_deck_has_no_warnings_shows_no_list() {
    let handle = mount_page(warned(used_page(), 0), YOU, false).await;

    assert_eq!(
        texts(&handle, ".seating-position .deck-warnings").len(),
        1,
        "Daisy's alone"
    );
    assert!(texts(&handle, ROLANDS).is_empty());
}

#[wasm_bindgen_test]
async fn the_row_of_an_investigator_killed_or_insane_shows_no_warnings() {
    for fate in [InvestigatorFate::Killed, InvestigatorFate::Insane] {
        let view = used_page_with(daisy_was(fate)).view();
        let handle = mount_page(warned(warned(view, 0), 1), YOU, false).await;

        assert!(texts(&handle, DAISYS).is_empty(), "{fate:?}");
        assert_eq!(texts(&handle, ROLANDS), WARNINGS, "Roland is alive");
    }
}
