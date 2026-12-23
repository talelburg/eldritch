//! Headless acceptance: feeding `Hello`/`Applied` updates the signal and
//! the DOM rendered from it.
//!
//! wasm32-only (browser DOM); native jobs skip.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::state::GameStateBuilder;
use game_core::test_support;
use leptos::prelude::Update;
use leptos::task;
use protocol::lobby::Member;
use protocol::membership::Membership;
use protocol::{AccountId, LogPosition, ServerMessage};
use wasm_bindgen_test::*;
use web::store::{self, ClientState};

use crate::common;

#[wasm_bindgen_test]
async fn hello_renders_state_present() {
    // The investigator panel's modified maximums start from `max_health()` /
    // `max_sanity()`, which resolve the investigator card's capacity from the registry.
    // The fixture investigator uses the synthetic `TEST_INV` code (8/8).
    // Mount on an empty store, then feed it a `Hello`; the board stays mounted
    // (attached to the DOM) for the assertions.
    let board = common::mount_board(ClientState::default(), test_support::TEST_REGISTRIES).await;
    let root_html = || board.root.inner_html();

    assert!(
        root_html().contains("&lt;no game&gt;"),
        "before: {}",
        root_html()
    );

    let game = GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .build();
    board.store.update(|s| {
        store::reduce(
            s,
            ServerMessage::Hello {
                build: protocol::build_id().to_string(),
                you: common::YOU,
                creator: common::YOU,
                members: vec![common::you_member()],
                assigned: common::you_hold(Some(&game), None),
                online: common::all_online(&[common::you_member()]),
                prompt: LogPosition(0),
                state: Box::new(game),
                outcome: EngineOutcome::Done,
                log: Vec::new(),
                campaign: common::a_campaign(),
            },
        );
    });

    // CSR render effects flush on the next executor tick, not synchronously
    // with `update`. Yield so the DOM reflects the new signal value.
    task::tick().await;

    // With a game, the board renders: the dock and its tabs.
    assert!(root_html().contains("inv-tabs"), "after: {}", root_html());
}

#[wasm_bindgen_test]
fn members_replaces_the_member_list_the_hello_named() {
    let game = GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .build();
    let mut client = common::hello(game, EngineOutcome::Done);
    assert_eq!(
        client.membership,
        Some(Membership::new(common::YOU, vec![common::you_member()])),
        "Hello names the creator and the members"
    );

    let jo = Member {
        account: AccountId(3),
        display_name: "Jo".to_string(),
    };
    store::reduce(
        &mut client,
        ServerMessage::Members(vec![common::you_member(), jo.clone()]),
    );

    assert_eq!(
        client.membership,
        Some(Membership::new(common::YOU, vec![common::you_member(), jo])),
        "the members are replaced and the creator is unchanged"
    );
}
