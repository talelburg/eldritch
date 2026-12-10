//! A `PickMultiple`'s selection lasts as long as the prompt it was made for.
//!
//! Clicking Confirm leaves it shown, and a `Rejected` leaves it too, so the
//! player can correct or retry the answer. A new prompt starts empty: each
//! prompt's option ids index its own candidates, so a leftover id would name a
//! different card.
#![cfg(target_arch = "wasm32")]

use game_core::action::InputResponse;
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget, PickCount, Responder,
};
use game_core::state::{GameState, GameStateBuilder, InvestigatorId};
use game_core::test_support::{self, seat};
use leptos::task;
use protocol::event_log::Answered;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, LogPosition, Refusal, ServerMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::{HtmlButtonElement, HtmlElement};

use crate::common::{self, BoardHandle};

const INV: InvestigatorId = InvestigatorId(1);

/// Seat 1 alone, holding three cards.
fn game() -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(INV.0)
                .as_card("01001")
                .hand(["01020", "01021", "01022"]),
        )
        .build()
}

/// A hand-size discard of exactly two of seat 1's three cards.
fn discard_two() -> EngineOutcome {
    let options = (0..3u8)
        .map(|hand_index| {
            ChoiceOption::new(
                OptionId(u32::from(hand_index)),
                format!("card {hand_index}"),
            )
            .at(OptionTarget::HandCard {
                investigator: INV,
                hand_index,
            })
        })
        .collect();
    test_support::awaiting_request(
        InputRequest::pick_multiple("Choose 2 cards to discard", options, PickCount::exactly(2))
            .answered_by(Responder::Investigator(INV)),
    )
}

/// The docked investigator's hand slots matching `sel`.
fn hand_slots(board: &BoardHandle, sel: &str) -> Vec<HtmlElement> {
    let slots = board
        .root
        .query_selector_all(&format!(".dock .investigator {sel}"))
        .expect("query");
    (0..slots.length())
        .filter_map(|i| slots.item(i))
        .filter_map(|node| node.dyn_into::<HtmlElement>().ok())
        .collect()
}

fn confirm(board: &BoardHandle) -> HtmlButtonElement {
    common::one(&board.root, ".dock .prompt-strip .confirm")
        .dyn_into::<HtmlButtonElement>()
        .expect("a button")
}

/// Mount the discard and select its first and third cards.
async fn two_selected() -> BoardHandle {
    let board = common::mount_game(game(), discard_two()).await;
    let slots = hand_slots(&board, ".hand-slot");
    slots[0].click();
    slots[2].click();
    task::tick().await;
    assert_eq!(hand_slots(&board, ".hand-slot.selected").len(), 2);
    board
}

fn the_two_picked() -> InputResponse {
    InputResponse::PickMultiple {
        selected: vec![OptionId(0), OptionId(2)],
    }
}

#[wasm_bindgen_test]
async fn a_rejected_confirm_keeps_the_selection_for_a_retry() {
    let mut board = two_selected().await;
    confirm(&board).click();
    task::tick().await;
    assert_eq!(common::submitted(&mut board), the_two_picked());

    common::arrives(
        &board,
        ServerMessage::Rejected(Refusal::Engine("no".to_string())),
    )
    .await;
    assert_eq!(
        hand_slots(&board, ".hand-slot.selected").len(),
        2,
        "both picks survive the rejection"
    );
    assert!(!confirm(&board).disabled(), "Confirm is still live");

    confirm(&board).click();
    task::tick().await;
    assert_eq!(common::submitted(&mut board), the_two_picked());
}

/// Clicking Confirm sends the answer and leaves the picks shown until the
/// server says what became of it.
#[wasm_bindgen_test]
async fn confirm_leaves_the_selection_shown() {
    let board = two_selected().await;
    confirm(&board).click();
    task::tick().await;
    assert_eq!(hand_slots(&board, ".hand-slot.selected").len(), 2);
}

/// The `Applied` that answers the prompt at log position 0 and leaves
/// `outcome` live at position 1.
fn next_prompt(outcome: EngineOutcome) -> ServerMessage {
    ServerMessage::Applied(Applied {
        answered: LogPosition(0),
        by: INV,
        response: LoggedResponse::Confirm,
        what: Answered::Confirm,
        prompt: LogPosition(1),
        state: Box::new(game()),
        events: Vec::new(),
        outcome,
    })
}

/// Back-to-back discards: option 0 of the next one may be a different card,
/// so nothing carries over.
#[wasm_bindgen_test]
async fn the_next_pick_starts_with_nothing_selected() {
    let board = two_selected().await;
    confirm(&board).click();
    task::tick().await;
    common::arrives(&board, next_prompt(discard_two())).await;
    assert!(
        hand_slots(&board, ".hand-slot.selected").is_empty(),
        "the new prompt starts empty"
    );
    assert_eq!(
        hand_slots(&board, ".hand-slot.selectable").len(),
        3,
        "and offers the hand again"
    );
}
