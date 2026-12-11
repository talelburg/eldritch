//! Headless tests for the committed cards on the skill-test panel.
//!
//! The running example is [`common::skill_test`]'s: Daisy Walker's Fearless
//! 01067 and Roland Banks's Guts 01089 committed to Roland's Willpower test.
//!
//! The panel shows each committed card as a tile labelled with its committer.
//! At ST.7's result-order pick, each option anchored to a committed card
//! (`OptionTarget::CommittedCard`) opens a context menu on its tile, and the
//! prompt strip carries none of them.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use game_core::action::InputResponse;
use game_core::engine::{EngineOutcome, OptionId};
use game_core::state::SkillKind;
use leptos::prelude::*;
use leptos::task;
use protocol::{AccountId, Assignment};
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::skill_test::{
    apply, fearless_and_guts_committed, result_order_pick, started, DAISY, ROLAND,
};
use crate::common::{self, BoardHandle};

/// The committed card named `name` on the panel.
fn tile(board: &BoardHandle, name: &str) -> Element {
    common::named(
        &board.root,
        ".skill-test-panel .committed-card",
        ".tile-name",
        name,
    )
}

/// The panel's committed cards, each as its name and its committer.
fn committed(board: &BoardHandle) -> Vec<(String, String)> {
    let all = board
        .root
        .query_selector_all(".skill-test-panel .committed-card")
        .expect("query");
    (0..all.length())
        .filter_map(|i| all.item(i))
        .filter_map(|node| wasm_bindgen::JsCast::dyn_into::<Element>(node).ok())
        .map(|card| {
            (
                common::text_of(&card, ".tile-name"),
                common::text_of(&card, ".committed-by"),
            )
        })
        .collect()
}

/// The panel's header names Roland, the skill and the difficulty, and beneath
/// it the panel shows each committed card, in the order committed, labelled
/// with whoever committed it, and with its skill icons: Fearless's one
/// `[willpower]`, Guts's two.
#[wasm_bindgen_test]
async fn the_panel_names_the_test_and_shows_each_committed_card_with_its_committer() {
    let game = fearless_and_guts_committed();
    let board = common::mount_game(game.clone(), EngineOutcome::Done).await;
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    task::tick().await;

    assert_eq!(
        common::text_of(&board.root, ".skill-test-panel .stp-header"),
        "Roland Banks — Willpower vs 3"
    );
    assert_eq!(
        committed(&board),
        [
            (String::from("Fearless"), String::from("Daisy Walker")),
            (String::from("Guts"), String::from("Roland Banks")),
        ]
    );
    let icons = |name| common::count(&tile(&board, name), ".skill-icon--willpower");
    assert_eq!((icons("Fearless"), icons("Guts")), (1, 2));
}

/// At ST.7's result-order pick, each committed card's result is picked on
/// its own tile: the tile glows, and a click opens a context menu naming the
/// result, even though it is the tile's only option (ADR 0011's board-entity
/// rule). The menu submits that option.
#[wasm_bindgen_test]
async fn at_st7_a_committed_cards_result_is_picked_from_its_tile() {
    let mut board = common::mount_game(fearless_and_guts_committed(), result_order_pick()).await;
    for name in ["Fearless", "Guts"] {
        assert!(
            tile(&board, name).class_list().contains("actionable"),
            "{name} glows"
        );
    }

    common::click(&common::one(&tile(&board, "Guts"), ".menu-hit"));
    task::tick().await;
    let menu = common::one(&board.root, ".context-menu");
    assert_eq!(
        common::texts_in(&menu, ".menu-item"),
        ["Result of Guts"],
        "the menu names the tile's own result alone"
    );
    common::click(&common::one(&menu, ".menu-item"));
    task::tick().await;
    assert_eq!(
        common::submitted(&mut board),
        InputResponse::PickSingle(OptionId(2))
    );
}

/// The prompt strip carries none of the committed cards' options, so each
/// option has one home. It keeps the pick's un-anchored option: Rotting
/// Remains' own result, whose card is in limbo with no board surface.
#[wasm_bindgen_test]
async fn at_st7_the_strip_carries_no_committed_cards_option() {
    let board = common::mount_game(fearless_and_guts_committed(), result_order_pick()).await;

    assert_eq!(
        common::texts_in(&board.root, ".prompt-strip .strip-option"),
        ["Result of Rotting Remains"]
    );
}

/// An account that doesn't hold the performer sees the committed cards, each
/// with its committer, but no control on them: the pick is Roland's.
#[wasm_bindgen_test]
async fn an_account_not_answering_the_pick_sees_the_committed_cards_without_controls() {
    let board = common::mount_game(fearless_and_guts_committed(), result_order_pick()).await;
    board.store.update(|s| {
        s.assigned = Assignment::all_to(AccountId(2), [ROLAND, DAISY]);
    });
    task::tick().await;

    assert_eq!(committed(&board).len(), 2, "both cards still show");
    assert!(
        common::absent(&board.root, ".committed-card.actionable"),
        "no tile glows"
    );
    assert!(
        common::absent(&board.root, ".committed-card .menu-hit"),
        "and no tile opens a menu"
    );
}

/// A press on a tile with a live option opens its menu rather than starting a
/// drag of the panel: a drag captures the pointer to the panel, and the click
/// that opens the menu would then land on the panel instead of the tile.
#[wasm_bindgen_test]
async fn a_press_on_a_glowing_tile_does_not_drag_the_panel() {
    let board = common::mount_game(fearless_and_guts_committed(), result_order_pick()).await;
    let hit = common::one(&tile(&board, "Guts"), ".menu-hit");

    common::pointer_at(&hit, "pointerdown", 200, 200);
    common::pointer_at(&hit, "pointermove", 320, 140);
    common::pointer_at(&hit, "pointerup", 320, 140);
    task::tick().await;
    let style = common::one(&board.root, ".skill-test-panel")
        .get_attribute("style")
        .unwrap_or_default();
    assert!(
        style.contains("--drag-x: 0px; --drag-y: 0px"),
        "the panel has not moved: {style}"
    );
}

/// The skill-test panel's board, at ST.1 of Roland's Willpower test with
/// Fearless and Guts committed, and `style.css` in force.
async fn panel_with_committed_cards() -> BoardHandle {
    common::inject_style();
    let game = fearless_and_guts_committed();
    let board = common::mount_game(game.clone(), EngineOutcome::Done).await;
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    task::tick().await;
    board
}

/// Each committed card shows `ArkhamDB`'s scan of its front, named for the
/// card, with its committer still beneath it.
#[wasm_bindgen_test]
async fn a_committed_card_shows_its_card_image_with_its_committer() {
    let board = panel_with_committed_cards().await;
    let fearless = tile(&board, "Fearless");

    let img = common::one(&fearless, ".card-image > img");
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(
        src.starts_with(common::STUB_IMAGE_BASE),
        "from the provided base: {src}"
    );
    assert!(src.ends_with("/bundles/cards/01067.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Fearless"));
    assert_eq!(common::text_of(&fearless, ".committed-by"), "Daisy Walker");
    assert!(
        common::shown(&common::one(&fearless, ".committed-by")),
        "the committer shows beside the image"
    );
}

/// A committed card whose image fails falls back to its tile, and its hover to
/// the whole card.
#[wasm_bindgen_test]
async fn a_committed_card_whose_image_fails_shows_its_tile_and_hovers_its_card() {
    let board = panel_with_committed_cards().await;
    let guts = tile(&board, "Guts");

    common::fail_image(&common::one(&guts, ".card-image > img")).await;
    let fallback = common::one(&guts, ".tile");
    assert!(common::shown(&fallback), "the tile stands in for the image");
    assert_eq!(common::text_of(&fallback, ".tile-name"), "Guts");

    common::hover(&guts).await;
    let card = common::one(&common::one(&guts, ".popover"), ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Guts");
    common::unhover(&guts).await;
}
