//! A board leaves the shared page with the test that mounted it.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::state::GameStateBuilder;
use wasm_bindgen_test::*;

use crate::common;

/// Boards left on the page are laid out again by every later layout test.
#[wasm_bindgen_test]
async fn a_board_is_on_the_page_until_its_handle_is_dropped() {
    let game = GameStateBuilder::new().build();
    let board = common::mount_game(game, EngineOutcome::Done).await;
    let root = board.root.clone();

    let kept = board.into_root();
    assert!(root.is_connected(), "its root keeps it there");

    drop(kept);
    assert!(!root.is_connected(), "dropped, it is gone");
}
