//! The hand as card images: each hand card shows `ArkhamDB`'s scan of its front,
//! hovering it shows that image at native size, and a card whose image fails
//! to load falls back to the tile in the slot and the whole `Card` in the
//! hover.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert `src` and `alt`, and fire `error` themselves to drive the
//! fallback.
//! Machete 01020 is a real corpus card, named as `core.json` prints it.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::state::GameStateBuilder;
use game_core::test_support::seat;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common;

/// Machete: a Guardian asset.
const MACHETE: &str = "01020";

/// Roland Banks holding only Machete; Machete's hand slot.
async fn machetes_slot() -> Element {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001").hand([MACHETE]))
        .build();
    let root = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        &cards::TEST_REGISTRY,
    )
    .await
    .root;
    common::one(&root, ".dock .hand .hand-slot")
}

#[wasm_bindgen_test]
async fn a_hand_card_shows_its_card_image_named_for_the_card() {
    let slot = machetes_slot().await;
    let img = common::one(&slot, "img");

    let src = img.get_attribute("src").unwrap_or_default();
    assert!(
        src.starts_with(common::STUB_IMAGE_BASE),
        "from the provided base: {src}"
    );
    assert!(src.ends_with("/bundles/cards/01020.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Machete"));
}

/// The stub base serves an image that loads, so a card image stands until a
/// test fails it: a layout test measures the image, never its fallback.
#[wasm_bindgen_test]
async fn a_stub_card_image_loads_and_stands() {
    let slot = machetes_slot().await;
    let img = common::one(&slot, "img");

    assert!(common::decodes(&img).await, "the stub image loads");
    let wrapper = common::one(&slot, ".card-image");
    assert!(!wrapper.class_list().contains("broken"));
    assert!(common::shown(&img), "the image stands");
}

#[wasm_bindgen_test]
async fn hovering_a_hand_card_shows_its_card_image_at_native_size() {
    let slot = machetes_slot().await;

    common::hover(&slot).await;
    let popover = common::one(&slot, ".popover");
    let img = common::one(&popover, "img");
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(src.ends_with("/bundles/cards/01020.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Machete"));
    assert_eq!(
        common::computed(&img, "width"),
        "300px",
        "ArkhamDB's 300 px"
    );
    common::unhover(&slot).await;
}

#[wasm_bindgen_test]
async fn a_hand_card_whose_image_fails_shows_its_tile_and_hovers_its_card() {
    let slot = machetes_slot().await;

    common::fail_image(&common::one(&slot, "img")).await;
    let tile = common::one(&slot, ".tile");
    assert!(common::shown(&tile), "the tile stands in for the image");
    assert_eq!(common::text_of(&tile, ".tile-name"), "Machete");
    assert!(
        !common::shown(&common::one(&slot, "img")),
        "the broken image"
    );

    common::hover(&slot).await;
    let popover = common::one(&slot, ".popover");
    let card = common::one(&popover, ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Machete");
    common::unhover(&slot).await;
}
