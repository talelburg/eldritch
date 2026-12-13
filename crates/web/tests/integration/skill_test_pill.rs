//! Headless tests for the skill-test panel's collapse to a one-line pill.
//!
//! During a long test the panel covers part of the map, so a player collapses
//! it to a pill naming the skill, the total, the difficulty, the step and the
//! commit count, and a click on the pill expands it again. A collapsed panel expands
//! on its own when it carries a control **this account** answers: the ST.7
//! pick's option on a committed card, or the acknowledge pause's Confirm. An
//! option on a surface that isn't drawn is unreachable (ADR 0011).
//!
//! The running example is `common::skill_test`'s: Daisy Walker's Fearless
//! 01067 and Roland Banks's Guts 01089 committed to Roland's Willpower test
//! against 3, which rests at Roland's commit (ST.2).
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::event::{Event, SuccessReason};
use game_core::state::SkillKind;
use leptos::prelude::*;
use leptos::task;
use protocol::{AccountId, Assignment};
use wasm_bindgen_test::*;

use crate::common::skill_test::{
    acknowledge_pause, fearless_and_guts_committed, result_order_pick, DAISY, ROLAND,
};
use crate::common::{self, BoardHandle};

/// The board on the running example with no prompt live, and the panel
/// collapsed.
async fn collapsed() -> BoardHandle {
    let board = common::mount_game(fearless_and_guts_committed(), EngineOutcome::Done).await;
    common::click(&common::one(&board.root, ".skill-test-panel .stp-collapse"));
    task::tick().await;
    assert!(is_collapsed(&board), "the panel collapsed");
    board
}

/// True iff the panel shows as its pill alone.
fn is_collapsed(board: &BoardHandle) -> bool {
    !common::absent(&board.root, ".skill-test-panel .stp-pill")
        && common::absent(&board.root, ".skill-test-panel .stp-header")
        && common::absent(&board.root, ".skill-test-panel .committed-card")
}

/// Roland's test resolved, succeeding by 1: what the store holds at the
/// acknowledge pause.
fn resolved(s: &mut web::store::ClientState) {
    s.last_skill_test_result = Some(Event::SkillTestSucceeded {
        investigator: ROLAND,
        skill: SkillKind::Willpower,
        reason: SuccessReason::Total,
        total: 4,
        difficulty: 3,
        margin: 1,
    });
}

#[wasm_bindgen_test]
async fn the_panel_collapses_to_a_pill_and_expands_on_click() {
    let board = collapsed().await;
    assert_eq!(
        common::text_of(&board.root, ".skill-test-panel .stp-pill"),
        "f 6 vs 3 · ST.2 · 2 committed"
    );

    common::click(&common::one(&board.root, ".skill-test-panel .stp-pill"));
    task::tick().await;
    assert!(!is_collapsed(&board), "a click on the pill expands it");
    assert_eq!(
        common::count(&board.root, ".skill-test-panel .committed-card"),
        2
    );
}

/// The pill's numbers hover, so it has no native tooltip to open over their
/// popovers, and a click on one of them expands the panel like any other.
#[wasm_bindgen_test]
async fn the_pill_has_no_tooltip_and_a_click_on_a_number_expands_it() {
    let board = collapsed().await;
    let pill = common::one(&board.root, ".skill-test-panel .stp-pill");
    assert_eq!(pill.get_attribute("title"), None);

    common::click(&common::one(&pill, ".stp-number--total"));
    task::tick().await;
    assert!(!is_collapsed(&board), "a click on the total expands it");
}

/// The ST.7 pick offers Roland's account an option on each committed card, so
/// the panel expands to draw the tiles that carry them.
#[wasm_bindgen_test]
async fn a_collapsed_panel_expands_when_the_st7_pick_offers_an_option_on_a_committed_card() {
    let board = collapsed().await;
    board.store.update(|s| {
        resolved(s);
        s.outcome = Some(result_order_pick());
    });
    task::tick().await;

    assert!(!is_collapsed(&board), "the panel expanded");
    assert_eq!(
        common::count(&board.root, ".skill-test-panel .committed-card.actionable"),
        2,
        "with both tiles' options in reach"
    );
}

#[wasm_bindgen_test]
async fn a_collapsed_panel_expands_when_the_acknowledge_pause_goes_live() {
    let board = collapsed().await;
    board.store.update(|s| {
        resolved(s);
        s.outcome = Some(acknowledge_pause());
    });
    task::tick().await;

    assert!(!is_collapsed(&board), "the panel expanded");
    assert!(
        !common::absent(&board.root, ".skill-test-panel .stp-confirm"),
        "with the pause's Confirm in reach"
    );
}

/// The panel expands only for the account that gets the control: an account
/// that holds neither investigator answers neither the pause nor the pick, so
/// its panel stays the way it left it.
#[wasm_bindgen_test]
async fn a_collapsed_panel_stays_collapsed_for_an_account_with_no_control() {
    let board = collapsed().await;
    board.store.update(|s| {
        s.assigned = Assignment::all_to(AccountId(2), [ROLAND, DAISY]);
        resolved(s);
        s.outcome = Some(acknowledge_pause());
    });
    task::tick().await;
    assert!(is_collapsed(&board), "at the acknowledge pause");

    board
        .store
        .update(|s| s.outcome = Some(result_order_pick()));
    task::tick().await;
    assert!(is_collapsed(&board), "at the ST.7 pick");
}

/// While the panel carries a control it offers no collapse: a collapsed panel
/// would hide the control.
#[wasm_bindgen_test]
async fn a_panel_carrying_a_control_offers_no_collapse() {
    let board = common::mount_game(fearless_and_guts_committed(), result_order_pick()).await;
    assert!(
        common::absent(&board.root, ".skill-test-panel .stp-collapse"),
        "no collapse at the ST.7 pick"
    );
}
