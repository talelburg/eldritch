//! Begin campaign, at the end of the lobby: the creator's button with what it
//! commits to, the line every other member sees in its place, and the
//! difficulty the campaign begins at.

use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use super::{
    click, mount_lobby, sent, tals_lobby_with_picks, tals_ready_lobby_with_picks, texts, DAISY,
    ROLAND, SAM,
};
use crate::common::{self, YOU};

#[wasm_bindgen_test]
async fn the_creator_begins_the_campaign_with_begin_campaign() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let mut handle = mount_lobby(tals_ready_lobby_with_picks(&picks), YOU, false).await;

    assert_eq!(
        texts(&handle, ".lobby button.begin-campaign"),
        ["Begin campaign"]
    );
    assert_eq!(
        texts(&handle, ".lobby .commits-to"),
        ["Begins with 2 investigators. They can't change after."]
    );
    assert!(texts(&handle, ".lobby .waiting").is_empty());

    click(&handle, ".lobby button.begin-campaign");
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::BeginCampaign));
}

#[wasm_bindgen_test]
async fn begin_campaign_with_one_pick_names_one_investigator() {
    let handle = mount_lobby(tals_ready_lobby_with_picks(&[(ROLAND, YOU)]), YOU, false).await;

    assert_eq!(
        texts(&handle, ".lobby .commits-to"),
        ["Begins with 1 investigator. They can't change after."]
    );
}

#[wasm_bindgen_test]
async fn begin_campaign_is_unavailable_until_there_is_a_pick() {
    let handle = mount_lobby(tals_lobby_with_picks(&[]), YOU, false).await;

    let begin = common::one(&handle.root, ".lobby button.begin-campaign")
        .dyn_into::<HtmlButtonElement>()
        .expect("a button");
    assert!(begin.disabled(), "a campaign with nobody can't begin");
    assert_eq!(
        texts(&handle, ".lobby .checklist li"),
        ["Nobody has picked an investigator yet."]
    );
    assert!(texts(&handle, ".lobby .commits-to").is_empty());
}

#[wasm_bindgen_test]
async fn every_other_member_sees_whom_the_lobby_waits_on() {
    let picks = [(DAISY, SAM)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), SAM, false).await;

    assert_eq!(
        texts(&handle, ".lobby .waiting"),
        ["Waiting for Tal to begin the campaign"]
    );
    assert!(texts(&handle, ".lobby button.begin-campaign").is_empty());
    assert!(
        texts(&handle, ".lobby .control-reason").is_empty(),
        "Begin campaign isn't Sam's, so nothing says why it can't be pressed"
    );
}

#[wasm_bindgen_test]
async fn the_lobby_shows_the_difficulty_and_no_seating() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), SAM, false).await;

    assert_eq!(
        texts(&handle, ".lobby .difficulty"),
        ["Difficulty: Standard"]
    );
    assert!(
        texts(&handle, ".lobby .seating-position").is_empty(),
        "positions and the lead are the campaign page's"
    );
    assert!(texts(&handle, ".lobby .lead-star").is_empty());
}
