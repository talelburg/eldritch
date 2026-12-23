//! What a taboo list says of a card, beneath the card's picture.
//!
//! A taboo version has the printed card's image, whose text isn't what it
//! plays by, so wherever such a card is shown whole the newest list's words
//! stand under it, with the image and with the text rendering that replaces a
//! failed one.
//!
//! The words are copied from list 010 in
//! `data/arkhamdb-snapshot/taboos.json`, where Dr. Milan Christopher's have
//! `[reaction]` for the icon.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::engine::EngineOutcome;
use game_core::state::{
    Continuation, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame, MythosResume,
    Phase,
};
use game_core::test_support::{self, location, seat, TestSession};
use leptos::prelude::*;
use leptos::task;
use wasm_bindgen_test::*;
use web::choice_row::{ChoiceRow, ChoiceRowView, RowCards};
use web::pile::Pile;
use web::registry::provide_registries;
use web_sys::Element;

use crate::common::skill_test::{self, DAISY};
use crate::common::{self, BoardHandle, Harness, ViewElement};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

const OLD_BOOK_OF_LORE: &str = "01031";
/// Elusive as printed.
const ELUSIVE: &str = "01050";
/// Elusive's taboo version, and what the lists say of it.
const TABOO_ELUSIVE: &str = "01050-t4";
const ELUSIVE_WORDS: &str = "This card now reads: \"Disengage from each enemy engaged with you \
                             and move to a connecting location with no enemies.\"";

/// Dr. Milan Christopher's taboo version, and what the lists say of him.
const TABOO_DR_MILAN: &str = "01033-t1";
const DR_MILANS_WORDS: [&str; 2] = [
    "This card's ",
    " ability now reads: \"After you successfully investigate, exhaust Dr. Milan Christopher...\"",
];

/// Roland Banks holding `hand`, with `style.css` in force.
async fn holding(hand: &[&str]) -> BoardHandle {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001").hand(hand.iter().copied()))
        .build();
    common::mount_game(state, EngineOutcome::Done).await
}

/// `picture`'s image stands, and the list's `words` are beneath it, no wider
/// than it is.
#[track_caller]
fn assert_words_beneath_the_image(shown_in: &Element, words: &str) {
    assert_eq!(common::texts_in(shown_in, ".taboo-words"), [words]);
    let image = common::rect(shown_in, ".card-image > img");
    let beneath = common::rect(shown_in, ".taboo-words");
    assert!(image.height() > 0.0, "the image stands");
    assert!(beneath.height() > 0.0, "the words show");
    assert!(
        beneath.top() >= image.bottom(),
        "the words start at {}, above the image's end at {}",
        beneath.top(),
        image.bottom()
    );
    assert!(
        beneath.width() <= image.width() + 1.0,
        "the words are {} wide under an image {} wide",
        beneath.width(),
        image.width()
    );
}

/// The whole card stands in for a failed image, and the list's `words` are
/// beneath it.
#[track_caller]
fn assert_words_beneath_the_card(shown_in: &Element, words: &str) {
    assert_eq!(common::texts_in(shown_in, ".taboo-words"), [words]);
    let card = common::rect(shown_in, ".card-image .card");
    let beneath = common::rect(shown_in, ".taboo-words");
    assert!(card.height() > 0.0, "the card stands in for the image");
    assert!(beneath.height() > 0.0, "the words show");
    assert!(beneath.top() >= card.bottom(), "the words are beneath it");
}

/// Two Elusives in one hand, one from a deck on a taboo list: each hovers to
/// the same picture, and only the taboo version's has the list's words.
#[wasm_bindgen_test]
async fn only_the_taboo_elusive_in_hand_hovers_to_the_lists_words() {
    let board = holding(&[TABOO_ELUSIVE, ELUSIVE]).await;
    let slots = common::all(&board.root, ".dock .hand .hand-slot");

    common::hover(&slots[0]).await;
    let popover = common::one(&slots[0], ".popover");
    common::assert_card_image(&common::one(&popover, "img"), "01050.png", "Elusive");
    assert_words_beneath_the_image(&popover, ELUSIVE_WORDS);
    common::unhover(&slots[0]).await;

    common::hover(&slots[1]).await;
    let popover = common::one(&slots[1], ".popover");
    common::assert_card_image(&common::one(&popover, "img"), "01050.png", "Elusive");
    assert!(common::absent(&popover, ".taboo-words"), "printed Elusive");
    common::unhover(&slots[1]).await;
}

/// Dr. Milan Christopher in play. His words name the ability by its icon,
/// drawn as card text draws it.
#[wasm_bindgen_test]
async fn a_taboo_dr_milan_in_play_hovers_to_the_lists_words_with_their_icon() {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001").in_play([TABOO_DR_MILAN]))
        .build();
    let board = common::mount_game(state, EngineOutcome::Done).await;
    let slot = common::one(&board.root, ".dock .in-play .card-slot");

    common::hover(&slot).await;
    let popover = common::one(&slot, ".popover");
    let icon = common::text_of(&popover, ".taboo-words .glyph--reaction");
    assert_words_beneath_the_image(&popover, &DR_MILANS_WORDS.join(&icon));
    common::unhover(&slot).await;
}

/// Committed to a skill test, and pictured as the card the test comes from. No
/// card's own test comes from either playable version, so the test is told to
/// name one.
#[wasm_bindgen_test]
async fn a_taboo_version_on_the_skill_test_panel_hovers_to_the_lists_words() {
    common::inject_style();
    let game = skill_test::testing_with_committed(&[(TABOO_ELUSIVE, DAISY)]);
    let game = skill_test::naming(game, Some(TABOO_ELUSIVE), None);
    let board = common::mount_game(game, EngineOutcome::Done).await;

    for card in [".committed-card", ".stp-picture"] {
        let host = common::one(&board.root, &format!(".skill-test-panel {card}"));
        common::hover(&host).await;
        assert_words_beneath_the_image(&common::one(&host, ".popover"), ELUSIVE_WORDS);
        common::unhover(&host).await;
    }
}

/// With no image to stand under, the words stay under the card that replaces it.
#[wasm_bindgen_test]
async fn a_taboo_version_whose_image_fails_hovers_to_its_card_over_the_lists_words() {
    let board = holding(&[TABOO_ELUSIVE]).await;
    let slot = common::one(&board.root, ".dock .hand .hand-slot");
    common::fail_image(&common::one(&slot, "img")).await;

    common::hover(&slot).await;
    assert_words_beneath_the_card(&common::one(&slot, ".popover"), ELUSIVE_WORDS);
    common::unhover(&slot).await;
}

/// A discard pile of a printed Elusive under a taboo one.
fn elusives_discarded() -> ViewElement {
    common::inject_style();
    let (_, view) = common::mount(|| {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        let cards = vec![CardCode::new(ELUSIVE), CardCode::new(TABOO_ELUSIVE)];
        view! { <Pile cards=cards label="Discard" empty_text="empty"/> }
    });
    view
}

/// The pile's top card, and each card of its list, hovers to a whole card.
#[wasm_bindgen_test]
async fn only_the_taboo_elusive_in_a_discard_pile_hovers_to_the_lists_words() {
    let pile = elusives_discarded();
    let top = common::one(&pile, ".pile-top");
    common::hover(&top).await;
    assert_words_beneath_the_image(&common::one(&top, ".popover"), ELUSIVE_WORDS);
    common::unhover(&top).await;

    common::click(&common::one(&pile, ".pile-count"));
    task::tick().await;
    let listed = common::all(&pile, ".pile-list .pile-card");
    common::hover(&listed[0]).await;
    assert_words_beneath_the_image(&common::one(&listed[0], ".popover"), ELUSIVE_WORDS);
    common::unhover(&listed[0]).await;

    common::hover(&listed[1]).await;
    let popover = common::one(&listed[1], ".popover");
    common::assert_card_image(&common::one(&popover, "img"), "01050.png", "Elusive");
    assert!(common::absent(&popover, ".taboo-words"), "printed Elusive");
    common::unhover(&listed[1]).await;
}

#[wasm_bindgen_test]
async fn a_discarded_taboo_version_whose_image_fails_hovers_to_its_card_over_the_lists_words() {
    let pile = elusives_discarded();
    let top = common::one(&pile, ".pile-top");
    common::fail_image(&common::one(&top, "img")).await;

    common::hover(&top).await;
    assert_words_beneath_the_card(&common::one(&top, ".popover"), ELUSIVE_WORDS);
    common::unhover(&top).await;
}

/// Old Book of Lore 01031 searches Roland's top 3 cards, a taboo Elusive and a
/// printed one among them.
#[wasm_bindgen_test]
async fn only_the_taboo_elusive_in_the_card_modal_stands_over_the_lists_words() {
    common::inject_style();
    let session = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .as_card("01001")
                .at(HERE)
                .deck([TABOO_ELUSIVE, ELUSIVE])
                .in_play([OLD_BOOK_OF_LORE]),
        )
        .open_turn(INV)
        .session()
        .activate(INV, OLD_BOOK_OF_LORE, 0);
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let h = Harness::mount(session.state().clone(), outcome).await;
    let shown = common::all(&h.board.root, ".card-modal .card-modal-card");
    assert_eq!(shown.len(), 2);

    assert_words_beneath_the_image(&shown[0], ELUSIVE_WORDS);
    let words = common::rect(&shown[0], ".taboo-words");
    let draw = common::rect(&shown[0], ".card-modal-verb");
    assert!(draw.top() >= words.bottom(), "Draw is beneath the words");
    assert!(common::absent(&shown[1], ".taboo-words"), "printed Elusive");

    common::fail_image(&common::one(&shown[0], ".card-image > img")).await;
    assert_words_beneath_the_card(&shown[0], ELUSIVE_WORDS);
}

/// The row is mounted on its own: what offers cards face up in play is
/// Scavenging 01073, which takes an Item, and neither playable version is one.
#[wasm_bindgen_test]
async fn only_the_taboo_elusive_in_a_choice_row_stands_over_the_lists_words() {
    common::inject_style();
    let (_, view) = common::mount(|| {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        let row = ChoiceRow {
            caption: "being chosen from".to_owned(),
            cards: RowCards::FaceUp(vec![CardCode::new(TABOO_ELUSIVE), CardCode::new(ELUSIVE)]),
        };
        view! { <ChoiceRowView row=row/> }
    });
    let shown = common::all(&view, ".choice-row-cards > *");
    assert_eq!(shown.len(), 2, "the words are no card of their own");

    assert_words_beneath_the_image(&shown[0], ELUSIVE_WORDS);
    assert!(common::absent(&shown[1], ".taboo-words"), "printed Elusive");

    common::fail_image(&common::one(&shown[0], ".card-image > img")).await;
    assert_words_beneath_the_card(&shown[0], ELUSIVE_WORDS);
}

/// No encounter card has a taboo version, so the drawn Ancient Evils 01166 is
/// replaced by Elusive on a board that is only looked at.
#[wasm_bindgen_test]
async fn a_drawn_taboo_version_stands_over_the_lists_words() {
    common::inject_style();
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(1).as_card("01001").at(HERE))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_agenda_deck(["01105"])
        .with_encounter_deck(["01166"])
        .with_interactive_acknowledge(true)
        .build();
    let session = TestSession::new(state, cards::TEST_REGISTRIES).confirm();
    let mut game = session.state().clone();
    game.continuations =
        test_support::from_frames_unchecked(game.continuations.iter().cloned().map(|mut frame| {
            if let Continuation::EncounterCard(drawn) = &mut frame {
                drawn.card = Some(CardCode::new(TABOO_ELUSIVE));
            }
            frame
        }));
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let board = common::mount_game(game, outcome).await;
    let drawn = common::one(&board.root, ".drawn-card");

    assert_words_beneath_the_image(&drawn, ELUSIVE_WORDS);

    common::fail_image(&common::one(&drawn, ".card-image > img")).await;
    assert_words_beneath_the_card(&drawn, ELUSIVE_WORDS);
}
