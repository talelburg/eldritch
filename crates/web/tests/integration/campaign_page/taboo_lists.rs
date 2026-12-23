//! The taboo lists of the campaign's decks on the campaign page: a living
//! investigator's row says which list their deck is on, and warns
//! of one Eldritch doesn't have, and one line above the rows says when those
//! playing are on different ones.

use cards::taboo;
use game_core::state::InvestigatorFate;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use crate::campaign_page::sitting_out::{daisy_was, sat_out};
use crate::campaign_page::{
    mount_page, page_arrives, stopped, tals_page_with, used_page, used_page_with, PICKS,
};
use crate::common::{self, YOU};
use crate::lobby::taboo_lists::{newer_list_warning, DIFFERING};
use crate::lobby::{click, sent, texts, DAISY, SAM};

/// The list line on Daisy's row, the first of [`PICKS`]' page.
const DAISYS: &str = ".seating-position:nth-child(1) .deck-taboo";
/// The list line on Roland's row, the second.
const ROLANDS: &str = ".seating-position:nth-child(2) .deck-taboo";

/// `view` with Daisy's deck on the taboo list `daisys` and Roland's on
/// `rolands`.
fn on_lists(
    mut view: CampaignPageView,
    daisys: Option<u32>,
    rolands: Option<u32>,
) -> CampaignPageView {
    view.investigators[0].decklist.taboo = daisys;
    view.investigators[1].decklist.taboo = rolands;
    view
}

#[wasm_bindgen_test]
async fn a_living_investigators_row_says_which_taboo_list_their_deck_is_on() {
    for (view, state) in [
        (tals_page_with(&PICKS), "not used yet"),
        (used_page(), "playing"),
        (sat_out(SAM, DAISY), "sitting out"),
    ] {
        for you in [SAM, YOU] {
            let handle = mount_page(on_lists(view.clone(), Some(10), None), you, false).await;
            assert_eq!(texts(&handle, DAISYS), ["Taboo list 10"], "{state}");
            assert!(texts(&handle, ROLANDS).is_empty(), "his is on none");
        }
    }
}

#[wasm_bindgen_test]
async fn the_row_of_an_investigator_killed_or_insane_names_no_taboo_list() {
    for fate in [InvestigatorFate::Killed, InvestigatorFate::Insane] {
        let view = used_page_with(daisy_was(fate)).view();
        let handle = mount_page(on_lists(view, Some(10), Some(10)), YOU, false).await;

        assert!(texts(&handle, DAISYS).is_empty(), "{fate:?}");
        assert_eq!(texts(&handle, ROLANDS), ["Taboo list 10"]);
    }
}

#[wasm_bindgen_test]
async fn a_row_whose_deck_is_on_a_newer_list_than_eldritch_has_warns_which_it_plays_by() {
    let newer = Some(taboo::newest_list() + 1);
    let handle = mount_page(on_lists(used_page(), newer, None), YOU, false).await;

    assert_eq!(
        texts(&handle, ".seating-position .deck-warnings li"),
        [newer_list_warning()]
    );
}

/// What the page says of Daisy's deck on list 10 beside Roland's on none.
const DAISYS_TEN_ROLANDS_NONE: &str =
    "These decks use different taboo lists: Daisy Walker's list 10, Roland Banks's none.";

/// The page of a campaign whose game can't be resumed keeps the rows, and so
/// the line above them.
#[wasm_bindgen_test]
async fn decks_on_different_taboo_lists_get_one_line_above_the_rows() {
    for view in [tals_page_with(&PICKS), used_page(), stopped()] {
        for you in [SAM, YOU] {
            let handle = mount_page(on_lists(view.clone(), Some(10), None), you, false).await;
            assert_eq!(
                texts(&handle, ".differing-lists:has(+ .seating)"),
                [DAISYS_TEN_ROLANDS_NONE]
            );
        }
        for list in [None, Some(10)] {
            let handle = mount_page(on_lists(view.clone(), list, list), YOU, false).await;
            assert!(texts(&handle, DIFFERING).is_empty(), "both on {list:?}");
        }
    }
}

/// Daisy sits out, is killed or is driven insane, which leaves Roland's deck
/// the only one played.
#[wasm_bindgen_test]
async fn the_line_counts_only_the_investigators_playing() {
    let not_playing = [
        sat_out(SAM, DAISY),
        used_page_with(daisy_was(InvestigatorFate::Killed)).view(),
        used_page_with(daisy_was(InvestigatorFate::Insane)).view(),
    ];
    let handle = mount_page(on_lists(used_page(), Some(10), None), YOU, false).await;
    for view in not_playing {
        page_arrives(&handle, on_lists(used_page(), Some(10), None), YOU).await;
        assert_eq!(texts(&handle, DIFFERING), [DAISYS_TEN_ROLANDS_NONE]);

        page_arrives(&handle, on_lists(view, Some(10), None), YOU).await;
        assert!(texts(&handle, DIFFERING).is_empty());
    }
}

#[wasm_bindgen_test]
async fn the_creator_can_start_with_decks_on_different_taboo_lists() {
    let view = on_lists(tals_page_with(&PICKS), Some(10), None);
    let mut handle = mount_page(view, YOU, false).await;
    assert_eq!(texts(&handle, DIFFERING).len(), 1);

    let start = ".campaign-page button.start";
    let button: HtmlButtonElement = common::one(&handle.root, start)
        .dyn_into()
        .expect("a button");
    assert!(!button.disabled());
    click(&handle, start);
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::Start));
}
