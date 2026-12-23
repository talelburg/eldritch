//! The taboo lists of the lobby's decks: each deck on one says which, and
//! is warned of one Eldritch doesn't have, and one line above them says when
//! they are on different ones.

use cards::taboo;
use leptos::task;
use protocol::{AccountId, ClientMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use crate::common::{self, BoardHandle, YOU};
use crate::lobby::{
    click, entry, mount_lobby, pick_of, sent, tals_ready_lobby_with_picks, texts, DAISY, ROLAND,
    SAM, SKIDS,
};

/// Tal's lobby, seen by `you`, with one ready pick for each of `decks`: an
/// investigator, the member who picked them, and the taboo list their deck is
/// on.
async fn lobby_on_lists(decks: &[(&str, AccountId, Option<u32>)], you: AccountId) -> BoardHandle {
    let picks: Vec<_> = decks.iter().map(|&(who, by, _)| (who, by)).collect();
    let mut view = tals_ready_lobby_with_picks(&picks);
    for &(who, _, list) in decks {
        pick_of(&mut view, who).deck.decklist.taboo = list;
    }
    mount_lobby(view, you, false).await
}

/// Skids' deck, yours, is on list 10, and Sam's Daisy's on none.
#[wasm_bindgen_test]
async fn a_deck_on_a_taboo_list_says_which_to_every_member_and_one_on_none_says_nothing() {
    for you in [YOU, SAM] {
        let handle = lobby_on_lists(&[(SKIDS, YOU, Some(10)), (DAISY, SAM, None)], you).await;

        assert_eq!(
            texts(&handle, &entry(SKIDS, ".deck-name + .deck-taboo")),
            ["Taboo list 10"],
            "under its name"
        );
        assert!(texts(&handle, &entry(DAISY, ".deck-taboo")).is_empty());
    }
}

/// The warning on a deck built on the list after the newest Eldritch has.
pub(crate) fn newer_list_warning() -> String {
    let newest = taboo::newest_list();
    let newer = newest + 1;
    format!(
        "Built on taboo list {newer}, which Eldritch doesn't have yet: it plays by list {newest}."
    )
}

#[wasm_bindgen_test]
async fn a_deck_on_a_newer_list_than_eldritch_has_is_warned_which_it_plays_by() {
    let newest = taboo::newest_list();
    let decks = [
        (SKIDS, YOU, Some(newest + 1)),
        (DAISY, SAM, Some(newest)),
        (ROLAND, SAM, None),
    ];
    let handle = lobby_on_lists(&decks, YOU).await;

    assert_eq!(
        texts(&handle, &entry(SKIDS, ".deck-warnings li")),
        [newer_list_warning()]
    );
    for agrees in [DAISY, ROLAND] {
        assert!(
            texts(&handle, &entry(agrees, ".deck-warnings")).is_empty(),
            "{agrees}"
        );
    }
}

/// The one line above the decks, said when their taboo lists differ.
pub(crate) const DIFFERING: &str = ".differing-lists";

#[wasm_bindgen_test]
async fn decks_on_different_taboo_lists_get_one_line_above_them_naming_each() {
    for you in [YOU, SAM] {
        let handle = lobby_on_lists(&[(SKIDS, YOU, Some(10)), (DAISY, SAM, None)], you).await;
        assert_eq!(
            texts(&handle, ".differing-lists:has(+ .lobby-pool)"),
            ["These decks use different taboo lists: \"Skids\" O'Toole's list 10, Daisy Walker's none."]
        );
    }

    let decks = [
        (ROLAND, YOU, Some(9)),
        (DAISY, SAM, Some(10)),
        (SKIDS, YOU, Some(10)),
    ];
    let handle = lobby_on_lists(&decks, YOU).await;
    assert_eq!(
        texts(&handle, DIFFERING),
        [
            "These decks use different taboo lists: Roland Banks's list 9, \
          Daisy Walker's list 10, \"Skids\" O'Toole's list 10."
        ]
    );
}

#[wasm_bindgen_test]
async fn decks_that_agree_on_a_taboo_list_and_a_single_deck_get_no_line() {
    for decks in [
        vec![(SKIDS, YOU, Some(10)), (DAISY, SAM, Some(10))],
        vec![(SKIDS, YOU, None), (DAISY, SAM, None)],
        vec![(SKIDS, YOU, Some(10))],
        vec![],
    ] {
        let handle = lobby_on_lists(&decks, YOU).await;
        assert!(texts(&handle, DIFFERING).is_empty(), "{decks:?}");
    }
}

#[wasm_bindgen_test]
async fn the_creator_can_begin_with_decks_on_different_taboo_lists() {
    let decks = [(SKIDS, YOU, Some(10)), (DAISY, SAM, None)];
    let mut handle = lobby_on_lists(&decks, YOU).await;
    assert_eq!(texts(&handle, DIFFERING).len(), 1);

    let begin = ".lobby button.begin-campaign";
    let button: HtmlButtonElement = common::one(&handle.root, begin)
        .dyn_into()
        .expect("a button");
    assert!(!button.disabled());
    click(&handle, begin);
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::BeginCampaign));
}
