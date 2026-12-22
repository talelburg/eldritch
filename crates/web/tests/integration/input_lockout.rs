//! While the client isn't connected, the board and its in-game modals take no
//! input: they sit in one wrapper carrying the HTML `inert` attribute at every
//! status but `Connected`, and while another screen is up. The home page, the
//! lobby and the terminal overlays sit outside it, and so does the banner that
//! says why the screen is locked. The lobby's own lock is tested in
//! `lobby/connection.rs`; the home page is inert only behind the sign-in
//! card.
//!
//! wasm32-only.
#![cfg(target_arch = "wasm32")]

use game_core::scenario::ScenarioId;
use leptos::prelude::*;
use leptos::task;
use protocol::lobby::{Lobby, Member};
use protocol::membership::Membership;
use protocol::SignInMethod;
use wasm_bindgen_test::*;
use web::store::{ClientState, ConnStatus, Screen};
use web_sys::Element;

use crate::common::{self, BoardHandle};

#[wasm_bindgen_test]
async fn the_board_is_inert_at_every_status_but_connected() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    let lock = handle.lock();
    assert!(
        lock.query_selector(".board").expect("query").is_some(),
        "the board sits inside the wrapper"
    );

    for status in common::every_status()
        .into_iter()
        .filter(|s| *s != ConnStatus::Connected)
    {
        handle.store.update(|s| s.status = status.clone());
        task::tick().await;
        assert!(
            lock.has_attribute("inert"),
            "{status:?} must leave the board inert"
        );
    }

    handle.store.update(|s| s.status = ConnStatus::Connected);
    task::tick().await;
    assert!(
        !lock.has_attribute("inert"),
        "Connected must leave the board live"
    );
}

/// Assert `sel` renders under `handle` with no `inert` ancestor, so it takes
/// clicks while the board is locked; return it.
fn rendered_and_live(handle: &BoardHandle, sel: &str, at: &str) -> Element {
    let el = handle
        .root
        .query_selector(sel)
        .expect("query")
        .unwrap_or_else(|| panic!("{at} must render {sel}"));
    common::assert_live(&el, &format!("{sel} at {at}"));
    el
}

#[wasm_bindgen_test]
async fn the_pre_game_screens_and_the_overlays_stay_clickable_while_the_board_is_locked() {
    let dev = SignInMethod {
        label: "Dev sign-in".to_string(),
        url: "/auth/dev".to_string(),
    };
    // A lobby renders only with one in the store, which no other screen reads.
    let lobby = Lobby::new(
        scenarios::night_of_the_zealot::CAMPAIGN.id.to_string(),
        ScenarioId::new("the-gathering"),
        Membership::new(
            common::YOU,
            vec![Member {
                account: common::YOU,
                display_name: "Tal".to_string(),
            }],
        ),
    )
    .view();
    for (screen, status, sel) in [
        (Screen::Home, ConnStatus::Connecting, ".home .home-new-game"),
        (Screen::Lobby, ConnStatus::Connected, ".lobby button.import"),
        (Screen::Board, ConnStatus::SignedOut(vec![dev]), ".sign-in"),
        (
            Screen::Board,
            ConnStatus::VersionMismatch,
            ".version-mismatch",
        ),
        (Screen::Board, ConnStatus::Unresumable, ".unresumable"),
    ] {
        // Signed in as the lobby's member, whom its import box is offered to.
        let state = ClientState {
            lobby: Some(lobby.clone()),
            you: Some(common::YOU),
            ..ClientState::default()
        };
        let handle = common::mount_board(state, cards::TEST_REGISTRIES).await;
        let at = format!("{screen:?} at {status:?}");
        handle.store.update(|s| {
            s.screen = screen;
            s.status = status;
        });
        task::tick().await;

        assert!(
            handle.lock().has_attribute("inert"),
            "{at} locks the board behind {sel}"
        );
        rendered_and_live(&handle, sel, &at);
    }
}

#[wasm_bindgen_test]
async fn the_sign_in_card_covers_a_home_page_that_takes_no_input_behind_it() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    handle.store.update(|s| {
        s.screen = Screen::Home;
        s.status = ConnStatus::SignedOut(vec![]);
    });
    task::tick().await;

    rendered_and_live(&handle, ".sign-in", "Home at SignedOut");
    let new_campaign = common::one(&handle.root, ".home .home-new-game");
    assert!(
        new_campaign.closest("[inert]").expect("closest").is_some(),
        "the home page takes no input behind the sign-in card"
    );
}

#[wasm_bindgen_test]
async fn a_disconnect_shows_reconnecting_over_the_locked_board() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    handle.store.update(|s| s.status = ConnStatus::Reconnecting);
    task::tick().await;

    let banner = rendered_and_live(&handle, ".lock-banner", "Reconnecting");
    assert_eq!(
        banner.text_content().as_deref(),
        Some("Reconnecting…"),
        "the banner says why the board is locked"
    );
}

#[wasm_bindgen_test]
async fn a_server_restart_shows_server_restarting_over_the_locked_board() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    handle.store.update(|s| s.status = ConnStatus::Restarting);
    task::tick().await;

    assert!(
        handle.lock().has_attribute("inert"),
        "a restart locks the board"
    );
    let banner = rendered_and_live(&handle, ".lock-banner", "Restarting");
    assert_eq!(
        banner.text_content().as_deref(),
        Some("Server restarting…"),
        "the banner says the server is restarting"
    );
}

#[wasm_bindgen_test]
async fn a_connection_that_failed_for_good_says_to_reload_over_the_locked_board() {
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    handle.store.update(|s| s.status = ConnStatus::Failed);
    task::tick().await;

    assert!(handle.lock().has_attribute("inert"), "the board is locked");
    let banner = rendered_and_live(&handle, ".lock-banner", "Failed");
    assert_eq!(
        banner.text_content().as_deref(),
        Some("Connection failed. Reload to try again.")
    );
}

#[wasm_bindgen_test]
async fn no_lock_banner_shows_at_any_other_status() {
    // `Reconnecting`, `Restarting` and `Failed` are the statuses with a
    // banner: the overlays explain themselves, and a first connect has nothing
    // to explain yet.
    let handle = common::mount_board(ClientState::default(), cards::TEST_REGISTRIES).await;
    for status in common::every_status()
        .into_iter()
        .filter(|s| !s.is_retrying() && *s != ConnStatus::Failed)
    {
        handle.store.update(|s| s.status = status.clone());
        task::tick().await;
        assert!(
            handle
                .root
                .query_selector(".lock-banner")
                .expect("query")
                .is_none(),
            "{status:?} must show no lock banner"
        );
    }
}
