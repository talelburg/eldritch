//! Start, on the campaign page: the creator's button naming the next
//! scenario, the line every other member sees in its place, and the one-off
//! strip a member on the page at Start sees on the board.

use game_core::engine::EngineOutcome;
use game_core::state::{GameState, GameStateBuilder, InvestigatorId};
use game_core::test_support;
use leptos::prelude::*;
use leptos::task;
use protocol::{AccountId, Assignment, ClientMessage, LogPosition, ServerMessage};
use wasm_bindgen_test::*;
use web::store::{self, ClientState, Screen};

use super::{mount_page, tals_page_with};
use crate::common::{self, YOU};
use crate::lobby::{click, mount_lobby, sent, tals_lobby_with_picks, texts, DAISY, ROLAND, SAM};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

#[wasm_bindgen_test]
async fn the_page_names_the_next_scenario_and_the_creator_starts_it() {
    let mut handle = mount_page(tals_page_with(&PICKS), YOU, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .next-scenario"),
        ["Next: The Gathering"]
    );
    assert_eq!(
        texts(&handle, ".campaign-page button.start"),
        ["Start The Gathering"]
    );
    assert!(texts(&handle, ".campaign-page .waiting").is_empty());

    click(&handle, ".campaign-page button.start");
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::Start));
}

#[wasm_bindgen_test]
async fn every_other_member_sees_whom_the_page_waits_on() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .next-scenario"),
        ["Next: The Gathering"]
    );
    assert_eq!(
        texts(&handle, ".campaign-page .waiting"),
        ["Waiting for Tal to start"]
    );
    assert!(texts(&handle, ".campaign-page button.start").is_empty());
}

#[wasm_bindgen_test]
async fn begin_campaign_moves_a_member_in_the_lobby_to_the_campaign_page() {
    let handle = mount_lobby(tals_lobby_with_picks(&PICKS), SAM, false).await;

    common::arrives(
        &handle,
        ServerMessage::CampaignPage {
            build: protocol::build_id().to_string(),
            you: SAM,
            view: tals_page_with(&PICKS),
            joined: false,
        },
    )
    .await;

    assert!(texts(&handle, ".lobby").is_empty(), "the lobby is gone");
    assert_eq!(
        texts(&handle, ".campaign-page .waiting"),
        ["Waiting for Tal to start"]
    );
}

#[wasm_bindgen_test]
async fn a_member_who_joined_in_the_lobby_is_not_told_to_watch_on_the_campaign_page() {
    let handle = mount_lobby(tals_lobby_with_picks(&PICKS), SAM, true).await;

    common::arrives(
        &handle,
        ServerMessage::CampaignPage {
            build: protocol::build_id().to_string(),
            you: SAM,
            view: tals_page_with(&PICKS),
            joined: false,
        },
    )
    .await;

    assert!(texts(&handle, ".campaign-page .joined-banner").is_empty());
}

/// The game Start seated from Sam's Daisy and Tal's Roland: Daisy in seat 1,
/// leading.
fn daisy_and_roland_seated() -> GameState {
    let mut daisy = test_support::test_investigator(1);
    daisy.name = "Daisy Walker".to_string();
    let mut roland = test_support::test_investigator(2);
    roland.name = "Roland Banks".to_string();
    GameStateBuilder::new()
        .with_investigator(daisy)
        .with_investigator(roland)
        .with_lead(InvestigatorId(1))
        .build()
}

/// The `Hello` frame each connection to the started game is sent, for the
/// account `you`.
fn hello_after_start(you: AccountId) -> String {
    let lobby = tals_lobby_with_picks(&[]);
    serde_json::to_string(&ServerMessage::Hello {
        build: protocol::build_id().to_string(),
        you,
        creator: lobby.membership.creator,
        online: common::all_online(&lobby.membership.members),
        members: lobby.membership.members,
        assigned: Assignment::from_iter([(InvestigatorId(1), SAM), (InvestigatorId(2), YOU)]),
        prompt: LogPosition(0),
        state: Box::new(daisy_and_roland_seated()),
        outcome: EngineOutcome::Done,
        log: Vec::new(),
    })
    .expect("a Hello serializes")
}

#[wasm_bindgen_test]
async fn a_member_at_start_sees_the_board_with_the_roster_and_its_lead() {
    let handle = mount_page(tals_page_with(&PICKS), YOU, false).await;

    handle
        .store
        .update(|s| _ = store::receive(s, handle.cards, &hello_after_start(YOU)));
    task::tick().await;

    assert_eq!(handle.store.with_untracked(|s| s.screen), Screen::Board);
    assert!(
        texts(&handle, ".campaign-page").is_empty(),
        "the campaign page is gone"
    );
    assert_eq!(
        texts(&handle, ".start-strip .strip-entry"),
        ["Daisy Walker (Sam) ★", "Roland Banks (Tal)"],
        "the roster in seating order, each with its member, and the lead"
    );

    click(&handle, ".start-strip button.dismiss");
    task::tick().await;
    assert!(
        texts(&handle, ".start-strip").is_empty(),
        "the strip is one-off"
    );
}

#[wasm_bindgen_test]
async fn a_connection_opening_on_a_started_game_shows_no_strip() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;

    handle
        .store
        .update(|s| _ = store::receive(s, handle.cards, &hello_after_start(SAM)));
    task::tick().await;

    assert_eq!(handle.store.with_untracked(|s| s.screen), Screen::Board);
    assert!(texts(&handle, ".start-strip").is_empty());
}
