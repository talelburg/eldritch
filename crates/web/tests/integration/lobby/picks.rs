//! The picks, each marked with who holds it: yours (Give up) or another
//! member's (their name and its deck, read-only). A new investigator is picked
//! in the box above them, until the lobby is full.

use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen_test::*;

use super::{
    click, entry, mount_lobby, sent, tals_lobby_with_picks, texts, AGNES, DAISY, ROLAND, SAM, SKIDS,
};
use crate::common::YOU;

#[wasm_bindgen_test]
async fn a_lobby_with_no_picks_lists_none() {
    let handle = mount_lobby(tals_lobby_with_picks(&[]), YOU, false).await;

    assert!(texts(&handle, ".pool-entry").is_empty());
    assert_eq!(
        texts(&handle, ".new-investigator button.import"),
        ["Import"]
    );
}

#[wasm_bindgen_test]
async fn the_picks_are_listed_by_name_in_the_order_they_were_made() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), YOU, false).await;

    assert_eq!(
        texts(&handle, ".pool-entry .pool-name"),
        ["Daisy Walker", "Roland Banks"]
    );
    assert_eq!(texts(&handle, ".pool-entry .pool-state"), ["Sam", "Yours"]);
}

#[wasm_bindgen_test]
async fn your_pick_is_given_up_with_give_up() {
    let mut handle = mount_lobby(tals_lobby_with_picks(&[(ROLAND, YOU)]), YOU, false).await;
    assert_eq!(texts(&handle, &entry(ROLAND, ".pool-state")), ["Yours"]);

    click(&handle, &entry(ROLAND, "button.give-up"));
    task::tick().await;

    match sent(&mut handle) {
        ClientMessage::GiveUp { investigator } => assert_eq!(investigator.as_str(), ROLAND),
        other => panic!("expected a GiveUp, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn another_members_pick_shows_who_holds_it_and_its_deck_read_only() {
    let handle = mount_lobby(tals_lobby_with_picks(&[(DAISY, SAM)]), YOU, false).await;

    assert_eq!(texts(&handle, &entry(DAISY, ".pool-state")), ["Sam"]);
    assert_eq!(texts(&handle, &entry(DAISY, ".deck-name")), ["A deck"]);
    assert!(
        texts(&handle, &entry(DAISY, "button")).is_empty(),
        "another member's pick offers no control"
    );
}

#[wasm_bindgen_test]
async fn the_new_investigator_box_says_the_lobby_is_full_once_four_are_picked() {
    let picks = [(ROLAND, YOU), (DAISY, SAM), (SKIDS, SAM), (AGNES, YOU)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), YOU, false).await;

    assert!(texts(&handle, ".new-investigator .import-box").is_empty());
    assert_eq!(
        texts(&handle, ".new-investigator .control-reason"),
        ["The lobby is full: 4 investigators are picked."]
    );
}

#[wasm_bindgen_test]
async fn the_new_investigator_box_is_offered_while_the_lobby_has_room() {
    let picks = [(ROLAND, YOU), (DAISY, SAM), (SKIDS, SAM)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), YOU, false).await;

    assert_eq!(
        texts(&handle, ".new-investigator button.import"),
        ["Import"]
    );
    assert!(texts(&handle, ".new-investigator .control-reason").is_empty());
}
