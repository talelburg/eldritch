//! Card backs: every face-down card shows the generic back of the deck it came
//! from (`GLOSSARY.md`, UI vocabulary, **Card back**). The player deck and a
//! player card face down in a choice show the player back; the encounter deck
//! and an encounter card face down in a choice show the encounter back.
//!
//! The backs are bundled with the client (`crates/web/assets/backs/`) and drawn
//! by `style.css` as a background, so no back puts a URL in the DOM. These tests
//! read the computed background against the injected stylesheet, and the
//! back's accessible name.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::engine::EngineOutcome;
use game_core::state::GameStateBuilder;
use game_core::test_support;
use leptos::prelude::*;
use leptos::task;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::card_image::CardBack;
use web::choice_row::{ChoiceRow, ChoiceRowView, RowCards};
use web_sys::Element;

use crate::common::{self, BoardElement};

/// The bundled image `back` is drawn with: the file name its computed
/// `background-image` ends in.
pub(crate) fn back_image(back: &Element) -> String {
    let image = common::computed(back, "background-image");
    let file = image
        .trim_end_matches("\")")
        .rsplit('/')
        .next()
        .unwrap_or_default();
    file.to_owned()
}

/// A board for one investigator with a 3-card deck and a 2-card encounter deck.
async fn board() -> BoardElement {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .with_encounter_deck([CardCode::new("_enc0"), CardCode::new("_enc1")])
        .build();
    common::mount_board(
        common::hello(state, EngineOutcome::Done),
        cards::TEST_REGISTRIES,
    )
    .await
    .into_root()
}

#[wasm_bindgen_test]
async fn the_player_deck_shows_the_player_card_back() {
    let root = board().await;
    let back = common::one(&root, ".player-deck .deck-back");

    assert_eq!(back_image(&back), "back_player.webp");
    assert_eq!(
        back.get_attribute("aria-label").as_deref(),
        Some("Player card back")
    );
}

#[wasm_bindgen_test]
async fn the_encounter_deck_shows_the_encounter_card_back() {
    let root = board().await;
    let back = common::one(&root, ".encounter-deck .deck-back");

    assert_eq!(back_image(&back), "back_encounter.webp");
    assert_eq!(
        back.get_attribute("aria-label").as_deref(),
        Some("Encounter card back")
    );
}

/// Mount a choice row laying out `cards`, and return its cards.
async fn choice_row(cards: RowCards) -> Element {
    common::inject_style();
    let row = ChoiceRow {
        caption: "being looked at".to_owned(),
        cards,
    };
    mount_to_body(move || view! { <div class="cb-root"><ChoiceRowView row=row.clone()/></div> });
    task::tick().await;
    common::one(&common::last_mounted(".cb-root"), ".choice-row-cards")
}

/// Scrying 01061 on an investigator's deck: the looked-at cards are player
/// cards, face down.
#[wasm_bindgen_test]
async fn a_player_card_face_down_in_a_choice_shows_the_player_card_back() {
    let cards = choice_row(RowCards::FaceDown(2, CardBack::Player)).await;
    let backs = cards.query_selector_all(".deck-back").expect("query");

    assert_eq!(backs.length(), 2);
    for i in 0..backs.length() {
        let back = backs.item(i).and_then(|n| n.dyn_into::<Element>().ok());
        let back = back.expect("a back");
        assert_eq!(back_image(&back), "back_player.webp");
    }
}

/// Scrying on the encounter deck: the looked-at cards are encounter cards.
#[wasm_bindgen_test]
async fn an_encounter_card_face_down_in_a_choice_shows_the_encounter_card_back() {
    let cards = choice_row(RowCards::FaceDown(1, CardBack::Encounter)).await;
    let back = common::one(&cards, ".deck-back");

    assert_eq!(back_image(&back), "back_encounter.webp");
    assert_eq!(
        back.get_attribute("aria-label").as_deref(),
        Some("Encounter card back")
    );
}

/// Research Librarian 01032 searches a whole deck: the row shows one player
/// back standing for it.
#[wasm_bindgen_test]
async fn a_searched_deck_shows_the_player_card_back() {
    let cards = choice_row(RowCards::Deck(CardBack::Player)).await;
    let back = common::one(&cards, ".deck-back");

    assert_eq!(back_image(&back), "back_player.webp");
}

/// Mysterious Chanting 01171 searches the encounter deck: the row shows one
/// encounter back standing for it.
#[wasm_bindgen_test]
async fn the_searched_encounter_deck_shows_the_encounter_card_back() {
    let cards = choice_row(RowCards::Deck(CardBack::Encounter)).await;
    let back = common::one(&cards, ".deck-back");

    assert_eq!(back_image(&back), "back_encounter.webp");
}
