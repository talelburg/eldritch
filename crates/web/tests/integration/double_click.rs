//! Regression for #588: the second click of a double-click doesn't reach a
//! board button.
//!
//! Back-to-back prompts often put their control in the same place. The first
//! click answers one prompt, its `Applied` arrives before the second click, and
//! the second would answer the new prompt unread. So a click whose click count
//! (`MouseEvent.detail`) is 2 or more is swallowed when it lands in a
//! `<button>`. Hand cards aren't buttons, so a fast select-then-deselect still
//! works, and an assign prompt's + and − submit nothing, so a fast pair of
//! presses still counts twice (`assign_prompt.rs`).
#![cfg(target_arch = "wasm32")]

use game_core::action::InputResponse;
use game_core::engine::{ChoiceOption, EngineOutcome, InputRequest, OptionId, Responder};
use game_core::state::{GameState, GameStateBuilder, InvestigatorId};
use game_core::test_support::{self, seat};
use leptos::task;
use wasm_bindgen_test::*;
use web_sys::{Element, MouseEvent, MouseEventInit};

use crate::common::{self, BoardHandle};

const INV: InvestigatorId = InvestigatorId(1);

/// Seat 1 alone, holding two cards.
fn game() -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(INV.0).as_card("01001").hand(["01020", "01021"]))
        .build()
}

/// A choice with no board surface, so its one option is a prompt-strip button.
fn strip_choice() -> EngineOutcome {
    test_support::awaiting_request(
        InputRequest::pick_single(
            "Choose one",
            vec![ChoiceOption::new(OptionId(0), "Carry on")],
        )
        .answered_by(Responder::Investigator(INV)),
    )
}

/// Dispatch a bubbling `click` on `el` whose click count is `detail`, as the
/// browser reports the `n`th click of a rapid series.
pub(crate) async fn click_counted(el: &Element, detail: i32) {
    let init = MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_detail(detail);
    let ev = MouseEvent::new_with_mouse_event_init_dict("click", &init).expect("a click");
    el.dispatch_event(&ev).expect("dispatch");
    task::tick().await;
}

fn strip_option(board: &BoardHandle) -> Element {
    common::one(&board.root, ".dock .prompt-strip .strip-option")
}

#[wasm_bindgen_test]
async fn a_second_click_on_a_strip_button_submits_nothing() {
    let mut board = common::mount_game(game(), strip_choice()).await;
    click_counted(&strip_option(&board), 2).await;
    assert!(
        board.rx.try_recv().is_err(),
        "no Submit for a double-click's second click"
    );
}

#[wasm_bindgen_test]
async fn a_first_click_on_a_strip_button_submits_once() {
    let mut board = common::mount_game(game(), strip_choice()).await;
    click_counted(&strip_option(&board), 1).await;
    assert_eq!(
        common::submitted(&mut board),
        InputResponse::PickSingle(OptionId(0))
    );
    assert!(board.rx.try_recv().is_err(), "exactly one Submit");
}

/// Hand cards aren't buttons: a quick second click on an offered card still
/// toggles it.
#[wasm_bindgen_test]
async fn a_second_click_on_a_hand_card_still_toggles_it() {
    let board = common::mount_game(
        game(),
        test_support::awaiting_commit_input("Commit", &[0, 1]),
    )
    .await;
    let slot = common::one(&board.root, ".dock .investigator .hand-slot.selectable");
    click_counted(&slot, 2).await;
    assert_eq!(
        common::count(&board.root, ".dock .investigator .hand-slot.selected"),
        1,
        "the card is selected"
    );
}
