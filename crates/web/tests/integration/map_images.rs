//! Map nodes as location card images: each location on the map is its card
//! image, the back side while it is unrevealed and the front once revealed,
//! with its clues as a corner badge. Hovering it shows the same image at
//! native size, and a node whose image fails falls back to the text card.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert `src` and `alt`, and fire `error` themselves to drive the
//! fallback.
//! The Study 01111 is a real corpus location, named as `core.json` prints it.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::state::{GameState, GameStateBuilder, LocationId};
use game_core::test_support::{location, seat};
use leptos::prelude::Update as _;
use leptos::task;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, BoardHandle};

const STUDY: LocationId = LocationId(1);

/// The Study, with `clues` on it, revealed or not, and Roland Banks in it.
fn study(revealed: bool, clues: u8) -> GameState {
    let mut study = location(STUDY).as_card("01111").clues(clues);
    if !revealed {
        study = study.unrevealed();
    }
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(study)
        .with_seat(seat(1).as_card("01001").at(STUDY))
        .build()
}

async fn mount(state: GameState) -> BoardHandle {
    common::inject_style();
    common::mount_board(
        common::hello(state, EngineOutcome::Done),
        cards::TEST_REGISTRIES,
    )
    .await
}

/// The `src` of the node's card image.
fn card_src(root: &Element) -> String {
    common::one(&common::study_node(root), ".card-image > img")
        .get_attribute("src")
        .unwrap_or_default()
}

/// The clue badges on the node's card image, by their text.
fn clue_badges(root: &Element) -> Vec<String> {
    common::texts_in(
        &common::study_node(root),
        ".card-image .corner-badge--clues",
    )
}

#[wasm_bindgen_test]
async fn an_unrevealed_location_shows_its_back_side_named_for_the_card() {
    let root = mount(study(false, 0)).await.into_root();
    let img = common::one(&common::study_node(&root), ".card-image > img");
    common::assert_card_image(&img, "01111b.png", "Study");
}

#[wasm_bindgen_test]
async fn a_revealed_location_shows_its_front() {
    let root = mount(study(true, 2)).await.into_root();
    let src = card_src(&root);
    assert!(src.ends_with("/bundles/cards/01111.png"), "{src}");
}

#[wasm_bindgen_test]
async fn revealing_a_location_switches_its_image_to_the_front() {
    let handle = mount(study(false, 2)).await;
    assert!(card_src(&handle.root).ends_with("01111b.png"));

    handle.store.update(|s| {
        let game = s.game.as_mut().expect("a game");
        game.locations.get_mut(&STUDY).expect("the Study").revealed = true;
    });
    task::tick().await;
    let src = card_src(&handle.root);
    assert!(src.ends_with("/bundles/cards/01111.png"), "{src}");
}

#[wasm_bindgen_test]
async fn a_revealed_locations_clues_are_a_badge_on_its_image() {
    let root = mount(study(true, 2)).await.into_root();
    assert_eq!(clue_badges(&root), ["2"]);
    let badge = common::one(&common::study_node(&root), ".corner-badge--clues");
    assert_eq!(badge.get_attribute("title").as_deref(), Some("2 clues"));
}

/// The printed card shows the clue value; a badge counts the clues on it, and
/// zero is none (`badge.rs`).
#[wasm_bindgen_test]
async fn a_location_with_no_clues_has_no_clue_badge() {
    let root = mount(study(true, 0)).await.into_root();
    assert_eq!(clue_badges(&root), Vec::<String>::new());
    assert!(
        common::absent(&common::study_node(&root), ".badge--clues"),
        "nor does its fallback header carry one"
    );
}

/// An unrevealed location's printed side has no clue value (RR glossary,
/// "Location Cards"), so the clues it holds are not shown.
#[wasm_bindgen_test]
async fn an_unrevealed_locations_clues_are_not_a_badge() {
    let root = mount(study(false, 3)).await.into_root();
    assert_eq!(clue_badges(&root), Vec::<String>::new());
}

#[wasm_bindgen_test]
async fn hovering_a_location_shows_its_card_image_at_native_size() {
    let root = mount(study(false, 0)).await.into_root();
    let study = common::study_node(&root);
    common::hover(&study).await;
    let popover = common::one(&study, ".popover");
    let img = common::one(&popover, "img");
    common::assert_card_image(&img, "01111b.png", "Study");
    assert_eq!(
        common::computed(&img, "width"),
        "300px",
        "ArkhamDB's 300 px"
    );
    common::unhover(&study).await;
}

/// The node is the card's shape, portrait, before any image loads: the shape
/// comes from the stylesheet, not the image.
#[wasm_bindgen_test]
async fn a_location_card_is_portrait() {
    let root = mount(study(true, 0)).await.into_root();
    let rect = common::one(&common::study_node(&root), ".card-image").get_bounding_client_rect();
    assert!(rect.height() > 0.0, "the card has a size: {rect:?}");
    let ratio = rect.width() / rect.height();
    assert!(
        (ratio - 300.0 / 419.0).abs() < 0.03,
        "a portrait card, 300:419; got {}x{}",
        rect.width(),
        rect.height()
    );
}

#[wasm_bindgen_test]
async fn a_location_whose_image_fails_shows_its_text_card() {
    let root = mount(study(true, 2)).await.into_root();
    let study = common::study_node(&root);
    common::fail_image(&common::one(&study, ".card-image > img")).await;
    let card = common::one(&study, ".loc-card");
    assert!(
        common::shown(&card),
        "the text card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".loc-name"), "Study");
    assert!(
        !common::shown(&common::one(&study, ".corner-badges")),
        "the header carries the clues; the badge stands down"
    );
}

/// The text card's header badges each open what their numeral is, in place of
/// the node's own popover: on a revealed location its shroud and clues, on an
/// unrevealed one that it has neither.
#[wasm_bindgen_test]
async fn the_text_cards_badges_open_what_they_count() {
    let cases = [
        (true, ["shroud 2", "clues 2"]),
        (
            false,
            ["unrevealed: no shroud value", "unrevealed: no clue value"],
        ),
    ];
    for (revealed, texts) in cases {
        let root = mount(study(revealed, 2)).await.into_root();
        let study = common::study_node(&root);
        common::fail_image(&common::one(&study, ".card-image > img")).await;
        let badges = common::all(&study, ".loc-head .badge");
        assert_eq!(badges.len(), 2);
        for (badge, text) in badges.iter().zip(texts) {
            common::assert_named(badge, text);
            common::hover(&study).await;
            common::hover(badge).await;
            assert_eq!(common::only_popover(&study), text);
            let popover = common::one(&study, ".popover");
            assert!(
                popover.closest(".loc-card").expect("closest").is_none(),
                "outside the badge, whose shape would cut it off"
            );
            assert_eq!(
                common::computed(&study, "z-index"),
                "21",
                "the node is lifted over later ones"
            );
            common::unhover(badge).await;
            common::unhover(&study).await;
        }
    }
}
