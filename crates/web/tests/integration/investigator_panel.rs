//! The dock's investigator block: the investigator's card image, landscape,
//! with the stat ledger beside it (spec #1431, ticket #1436).
//!
//! The image base is the tests' stub, so no image ever loads: these tests
//! assert `src` and `alt`, and fire `error` themselves to drive the fallback.
//! Roland Banks 01001 is a real corpus card: 9 health, 5 sanity, and willpower
//! 3, intellect 3, combat 4, agility 2, as `core.json` prints them.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::state::GameStateBuilder;
use game_core::test_support::seat;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common;

/// Roland Banks.
const ROLAND: &str = "01001";

/// Roland with 2 damage, 1 horror, 4 resources, 3 clues and 2 actions left;
/// the dock's investigator block.
async fn rolands_block() -> Element {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(ROLAND)
                .harm(2, 1)
                .resources(4)
                .clues(3)
                .actions(2),
        )
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        &cards::TEST_REGISTRY,
    )
    .await
    .root;
    common::one(&root, ".dock .investigator-block")
}

#[wasm_bindgen_test]
async fn the_investigator_shows_their_card_image_landscape() {
    let block = rolands_block().await;
    let img = common::one(&block, ".investigator-card img");

    let src = img.get_attribute("src").unwrap_or_default();
    assert!(
        src.starts_with(common::STUB_IMAGE_BASE),
        "from the provided base: {src}"
    );
    assert!(
        src.ends_with("/bundles/cards/01001.png"),
        "the front: {src}"
    );
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Roland Banks"));
    assert_eq!(
        common::computed(&img, "aspect-ratio"),
        "418 / 300",
        "an investigator's front is printed landscape"
    );
}

#[wasm_bindgen_test]
async fn hovering_the_investigator_shows_their_card_image_at_native_size() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");

    common::hover(&slot).await;
    let img = common::one(&common::one(&slot, ".popover"), "img");
    assert!(
        img.get_attribute("src")
            .unwrap_or_default()
            .ends_with("/bundles/cards/01001.png"),
        "the front"
    );
    assert_eq!(
        common::computed(&img, "width"),
        "418px",
        "ArkhamDB's landscape 418 px"
    );
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn an_investigator_whose_image_fails_shows_their_tile_and_hovers_their_card() {
    let block = rolands_block().await;
    let slot = common::one(&block, ".investigator-card .card-slot");

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::text_of(&tile, ".tile-name"), "Roland Banks");

    common::hover(&slot).await;
    let card = common::one(&common::one(&slot, ".popover"), ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Roland Banks");
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn the_ledger_beside_the_card_reads_each_stat_by_name() {
    let block = rolands_block().await;
    let ledger = common::one(&block, ".inv-ledger");

    assert_eq!(
        common::texts_in(&ledger, ".inv-stat dt"),
        common::names(&[
            "Health",
            "Sanity",
            "Resources",
            "Clues",
            "Actions",
            "Status"
        ])
    );
    // Health and sanity read as what remains of the printed maximum (#1431 G3).
    assert_eq!(common::text_of(&ledger, ".inv-hp dd"), "7/9");
    assert_eq!(common::text_of(&ledger, ".inv-san dd"), "4/5");
    assert!(
        common::text_of(&ledger, ".inv-resources dd").starts_with('4'),
        "four resources, then the Gain resource control"
    );
    assert_eq!(
        common::count(&ledger, ".inv-resources .resource-control"),
        1
    );
    assert_eq!(common::text_of(&ledger, ".inv-clues dd"), "3");
    assert_eq!(common::count(&ledger, ".inv-actions dd .pip"), 2);
    assert_eq!(common::text_of(&ledger, ".inv-status dd"), "Active");
}

#[wasm_bindgen_test]
async fn the_ledger_shows_the_printed_skill_values() {
    let block = rolands_block().await;
    let ledger = common::one(&block, ".inv-ledger");

    let skills: Vec<_> = (0..4)
        .map(|i| {
            let row = ledger
                .query_selector_all(".inv-skill")
                .expect("query")
                .item(i)
                .expect("four skill rows");
            let row: &Element = wasm_bindgen::JsCast::unchecked_ref(&row);
            (
                common::one(row, "dt .skill-icon")
                    .get_attribute("title")
                    .unwrap_or_default(),
                common::text_of(row, "dd"),
            )
        })
        .collect();
    assert_eq!(
        skills,
        [
            ("willpower".to_owned(), "3".to_owned()),
            ("intellect".to_owned(), "3".to_owned()),
            ("combat".to_owned(), "4".to_owned()),
            ("agility".to_owned(), "2".to_owned()),
        ]
    );
}

#[wasm_bindgen_test]
async fn the_ledger_sits_beside_the_card() {
    let block = rolands_block().await;
    let card = common::one(&block, ".investigator-card").get_bounding_client_rect();
    let ledger = common::one(&block, ".inv-ledger").get_bounding_client_rect();

    assert!(
        ledger.left() >= card.right(),
        "the ledger is to the card's right: card {}..{}, ledger {}",
        card.left(),
        card.right(),
        ledger.left()
    );
    assert!(
        ledger.height() > ledger.width() / 4.0,
        "a vertical ledger, not a bar: {}x{}",
        ledger.width(),
        ledger.height()
    );
}
