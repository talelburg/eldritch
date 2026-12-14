//! The pictures at the top of the skill-test panel: the card a test comes from,
//! and the enemy or the location it is made against, or the card that grants the
//! ability it comes from.
//!
//! The running example is Shrivelling 01060 (*"\[action\] Spend 1 charge:
//! **Fight.** This attack uses \[willpower\] instead of \[combat\] and deals +1
//! damage."*) used on the Ghoul Priest 01116, with the two cards of
//! [`common::skill_test`] committed.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use leptos::prelude::*;
use leptos::task;
use protocol::{AccountId, Assignment};
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::skill_test::{
    fearless_and_guts_committed, naming, naming_granted, DAISY, ROLAND,
};
use crate::common::{self, BoardHandle};

const SHRIVELLING: &str = "01060";
const GHOUL_PRIEST: &str = "01116";
const ROTTING_REMAINS: &str = "01163";
const LITA: &str = "01117";
const PARLOR: &str = "01115";

/// The board on a test that names `origin` and `target`, with `style.css` in
/// force.
async fn board_naming(origin: Option<&str>, target: Option<&str>) -> BoardHandle {
    common::inject_style();
    let game = naming(fearless_and_guts_committed(), origin, target);
    common::mount_game(game, EngineOutcome::Done).await
}

/// The panel's pictures, in order.
fn pictures(board: &BoardHandle) -> Vec<Element> {
    common::all(&board.root, ".skill-test-panel .stp-picture")
}

/// The names of the cards pictured, in order.
fn pictured(board: &BoardHandle) -> Vec<String> {
    common::image_alts(
        &board.root,
        ".skill-test-panel .stp-picture .card-image--slot > img",
    )
}

/// The two pictures and the arrow between them are in order from left to right,
/// above the header.
#[track_caller]
fn assert_one_row_above_the_header(board: &BoardHandle) {
    common::alone_on_the_page(&board.root, || {
        let cards: Vec<_> = pictures(board)
            .iter()
            .map(Element::get_bounding_client_rect)
            .collect();
        let arrow = common::rect(&board.root, ".stp-arrow");
        let header = common::rect(&board.root, ".stp-header");
        assert!(cards[0].right() <= arrow.left() && arrow.right() <= cards[1].left());
        assert!(cards.iter().all(|card| card.bottom() <= header.top()));
    });
}

/// Shrivelling, an arrow, then the Ghoul Priest.
#[wasm_bindgen_test]
async fn the_panel_pictures_the_card_used_then_the_enemy_above_the_header() {
    let board = board_naming(Some(SHRIVELLING), Some(GHOUL_PRIEST)).await;

    assert_eq!(pictured(&board), ["Shrivelling", "Ghoul Priest"]);
    assert_eq!(common::text_of(&board.root, ".stp-arrow"), "→");
    assert_one_row_above_the_header(&board);
}

/// The Parley is used on Lita Chantler 01117, so she comes first, and the arrow
/// points at her from the Parlor 01115: *"While Lita Chantler is not controlled
/// by a player, she gains: "\[action\]: **Parley.** Test \[intellect\] (4). If
/// you succeed, take control of Lita Chantler.""*
#[wasm_bindgen_test]
async fn the_parleys_panel_pictures_lita_then_the_parlor_that_grants_it() {
    common::inject_style();
    let game = naming_granted(fearless_and_guts_committed(), LITA, PARLOR);
    let board = common::mount_game(game, EngineOutcome::Done).await;

    assert_eq!(pictured(&board), ["Lita Chantler", "Parlor"]);
    assert_eq!(common::text_of(&board.root, ".stp-arrow"), "←");
    assert_one_row_above_the_header(&board);
}

/// Rotting Remains 01163's test is made against no card, so it is pictured
/// alone, with no arrow.
#[wasm_bindgen_test]
async fn a_treacherys_test_pictures_it_alone() {
    let board = board_naming(Some(ROTTING_REMAINS), None).await;

    assert_eq!(pictured(&board), ["Rotting Remains"]);
    assert!(common::absent(&board.root, ".stp-arrow"));
}

/// Each picture hovers to the card at native size.
#[wasm_bindgen_test]
async fn hovering_a_picture_opens_the_full_card() {
    let board = board_naming(Some(SHRIVELLING), Some(GHOUL_PRIEST)).await;

    assert_eq!(pictures(&board).len(), 2);
    for (picture, (file, name)) in pictures(&board)
        .iter()
        .zip([("01060.png", "Shrivelling"), ("01116.png", "Ghoul Priest")])
    {
        common::hover(picture).await;
        let large = common::one(&board.root, ".popover .card-image--hover > img");
        common::assert_card_image(&large, file, name);
        let width = large.get_bounding_client_rect().width();
        assert!((width - 300.0).abs() < 1.0, "{name} is {width}px wide");
        common::unhover(picture).await;
        assert!(common::absent(&board.root, ".popover"), "{name} closes");
    }
}

/// A picture whose image fails shows its tile and hovers to the whole card.
/// Two tiles and the arrow fit the panel.
#[wasm_bindgen_test]
async fn a_picture_whose_image_fails_shows_its_tile_and_hovers_its_card() {
    let board = board_naming(Some(SHRIVELLING), Some(GHOUL_PRIEST)).await;
    for (picture, name) in pictures(&board).iter().zip(["Shrivelling", "Ghoul Priest"]) {
        common::fail_image(&common::one(picture, ".card-image > img")).await;
        let tile = common::one(picture, ".tile");
        assert!(common::shown(&tile), "{name}'s tile stands in");
        assert_eq!(common::text_of(&tile, ".tile-name"), name);

        common::hover(picture).await;
        let card = common::one(&board.root, ".popover .card");
        assert!(common::shown(&card), "{name}'s whole card stands in");
        assert_eq!(common::text_of(&card, ".card-name"), name);
        common::unhover(picture).await;
    }

    common::alone_on_the_page(&board.root, || {
        let tiles = common::all(&board.root, ".stp-picture .tile");
        let end = tiles[1].get_bounding_client_rect().right();
        let room = common::rect(&board.root, ".stp-head").right();
        assert!(end <= room + 1.0, "the tiles end at {end} of {room}");
    });
}

/// The pill is the panel's one line, with no picture; expanding the panel brings
/// them back.
#[wasm_bindgen_test]
async fn the_collapsed_panel_shows_no_picture() {
    let board = board_naming(Some(SHRIVELLING), Some(GHOUL_PRIEST)).await;

    common::click(&common::one(&board.root, ".stp-collapse"));
    task::tick().await;
    assert!(pictures(&board).is_empty(), "no picture on the pill");
    assert!(common::absent(&board.root, ".stp-arrow"), "and no arrow");

    common::click(&common::one(&board.root, ".stp-pill"));
    task::tick().await;
    assert_eq!(pictured(&board), ["Shrivelling", "Ghoul Priest"]);
}

/// An account that plays none of the investigators sees the same pictures.
#[wasm_bindgen_test]
async fn a_viewer_holding_no_investigator_sees_the_pictures() {
    let board = board_naming(Some(SHRIVELLING), Some(GHOUL_PRIEST)).await;

    board.store.update(|s| {
        s.assigned = Assignment::all_to(AccountId(2), [ROLAND, DAISY]);
    });
    task::tick().await;

    assert_eq!(pictured(&board), ["Shrivelling", "Ghoul Priest"]);
}
