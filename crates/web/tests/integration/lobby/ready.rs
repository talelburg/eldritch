//! Ready marks in the lobby: every pick shows whether it is ready, its holder
//! marks it or takes the mark back, and Begin campaign waits for every mark
//! with a checklist naming who isn't ready.

use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use super::{
    click, entry, mount_lobby, sent, tals_lobby_with_picks, tals_ready_lobby_with_picks, texts,
    DAISY, ROLAND, SAM,
};
use crate::common::{self, YOU};

#[wasm_bindgen_test]
async fn every_pick_shows_its_mark_and_only_its_holder_can_mark_it_ready() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let mut handle = mount_lobby(tals_lobby_with_picks(&picks), YOU, false).await;

    assert_eq!(texts(&handle, &entry(DAISY, ".ready-mark")), ["Not ready"]);
    assert_eq!(texts(&handle, &entry(ROLAND, ".ready-mark")), ["Not ready"]);
    assert!(
        texts(&handle, &entry(DAISY, "button.set-ready")).is_empty(),
        "Daisy is Sam's to mark"
    );
    assert_eq!(
        texts(&handle, &entry(ROLAND, "button.set-ready")),
        ["Mark ready"]
    );

    click(&handle, &entry(ROLAND, "button.set-ready"));
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::SetReady {
            investigator,
            ready,
        } => assert_eq!((investigator.as_str(), ready), (ROLAND, true)),
        other => panic!("expected a SetReady, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn a_ready_pick_says_so_and_its_holder_can_take_the_mark_back() {
    let picks = [(ROLAND, YOU)];
    let mut handle = mount_lobby(tals_ready_lobby_with_picks(&picks), YOU, false).await;

    assert_eq!(texts(&handle, &entry(ROLAND, ".ready-mark")), ["Ready"]);
    click(&handle, &entry(ROLAND, "button.set-ready"));
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::SetReady { ready, .. } => assert!(!ready, "the mark is taken back"),
        other => panic!("expected a SetReady, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn begin_campaign_waits_for_every_mark_and_the_checklist_names_who_isnt_ready() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let handle = mount_lobby(tals_lobby_with_picks(&picks), YOU, false).await;

    let begin = common::one(&handle.root, ".lobby button.begin-campaign")
        .dyn_into::<HtmlButtonElement>()
        .expect("a button");
    assert!(begin.disabled());
    assert_eq!(
        texts(&handle, ".lobby .checklist li"),
        [
            "Daisy Walker isn't ready (Sam).",
            "Roland Banks isn't ready (Tal)."
        ]
    );
    assert!(texts(&handle, ".lobby .commits-to").is_empty());
}

#[wasm_bindgen_test]
async fn every_other_member_sees_the_checklist_too() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let mut view = tals_ready_lobby_with_picks(&picks);
    view.picks[0].ready = false;
    let handle = mount_lobby(view, SAM, false).await;

    assert_eq!(
        texts(&handle, ".lobby .checklist li"),
        ["Daisy Walker isn't ready (Sam)."]
    );
}

#[wasm_bindgen_test]
async fn once_everyone_is_ready_there_is_no_checklist() {
    let picks = [(DAISY, SAM), (ROLAND, YOU)];
    let handle = mount_lobby(tals_ready_lobby_with_picks(&picks), YOU, false).await;

    assert!(texts(&handle, ".lobby .checklist").is_empty());
}
