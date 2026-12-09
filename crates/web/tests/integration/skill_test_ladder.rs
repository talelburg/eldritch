//! Headless tests for the skill-test panel's step ladder, mounted with the board
//! at each stop a real test rests at.
//!
//! Appendix II, *Skill Test Timing*
//! (`data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md`): *"ST.1
//! Determine skill of test. Skill test of that type begins."* · *"\[free\]
//! PLAYER WINDOW"* · *"ST.2 Commit cards from hand to skill test."* · *"\[free\]
//! PLAYER WINDOW"* · … · *"ST.6 Determine success/failure of skill test."* ·
//! *"ST.7 Apply skill test results."* · *"ST.8 Skill test ends."* The ladder
//! lights the step the test is at and names an open player window; at ST.2 it
//! names whose commit is being asked.
//!
//! The running test is Roland Banks's Willpower test against 3, with Daisy
//! Walker beside him: Daisy commits Fearless 01067 and Roland Guts 01089, so the
//! success has two ST.7 results to order. Hyperawareness 01034 in Roland's play
//! area holds both player windows open (a window no one can play in is
//! skipped). Lucky! 01080 (*"Fast. Play when you would fail a skill test."*)
//! stops a failing test at ST.6.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use game_core::engine::{EngineOutcome, InputKind};
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, TestSession};
use wasm_bindgen_test::*;

use crate::common::{self, BoardHandle};

const HYPERAWARENESS: &str = "01034";
const FEARLESS: &str = "01067";
const GUTS: &str = "01089";
const LUCKY: &str = "01080";

const ROLAND: InvestigatorId = InvestigatorId(1);
const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(20);

/// Name seat `id`'s investigator `name`, as the ladder prints it.
fn named(session: TestSession, id: InvestigatorId, name: &'static str) -> TestSession {
    session.edit_state(move |state| {
        state
            .investigators
            .get_mut(&id)
            .expect("a seated investigator")
            .name = String::from(name);
    })
}

/// Roland's Willpower test against 3, resting at the window after ST.1, with
/// Daisy beside him. `interactive` sets the acknowledge pause.
fn rolands_test(interactive: bool) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Willpower, 3)
                .resources(5)
                .in_play([HYPERAWARENESS])
                .hand([GUTS])
                .deck(["01020"]),
        )
        .with_seat(seat(2).at(HERE).hand([FEARLESS]).harm(0, 1))
        .with_location(location(HERE))
        .with_seating([ROLAND, DAISY])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(ROLAND)
        .session()
        .edit_state(|state| state.interactive_acknowledge = interactive);
    named(
        named(session, ROLAND, "Roland Banks"),
        DAISY,
        "Daisy Walker",
    )
    .test_skill(ROLAND, SkillKind::Willpower, 3)
}

/// [`rolands_test`] past both commits, resting at the window after ST.2.
fn past_the_commits(interactive: bool) -> TestSession {
    rolands_test(interactive)
        .skip()
        .commit(&[FEARLESS])
        .commit(&[GUTS])
}

/// Mount the board on `session`'s state, with its live prompt, as the account
/// holding every investigator.
async fn mount(session: &TestSession) -> BoardHandle {
    let outcome = EngineOutcome::AwaitingInput {
        request: session.prompt().clone(),
    };
    common::mount_board(
        common::hello(session.state().clone(), outcome),
        &cards::TEST_REGISTRY,
    )
    .await
}

/// The ladder's lit rungs and its step line, as mounted at `session`.
async fn ladder_at(session: &TestSession) -> (Vec<String>, String) {
    let board = mount(session).await;
    let ladder = common::one(&board.root, ".skill-test-panel .stp-ladder");
    let rungs = common::texts_in(&ladder, ".stp-rung");
    assert_eq!(
        rungs,
        ["ST.1", "ST.2", "ST.3", "ST.4", "ST.5", "ST.6", "ST.7", "ST.8"],
        "one rung per rules step"
    );
    (
        common::texts_in(&ladder, ".stp-rung.lit"),
        common::text_of(&board.root, ".skill-test-panel .stp-step"),
    )
}

#[wasm_bindgen_test]
async fn the_window_after_st1_lights_st1_and_is_named() {
    let (lit, step) = ladder_at(&rolands_test(false)).await;
    assert_eq!(lit, ["ST.1"]);
    assert_eq!(step, "Player window before commits");
}

#[wasm_bindgen_test]
async fn a_helpers_commit_lights_st2_and_names_the_helper() {
    let (lit, step) = ladder_at(&rolands_test(false).skip()).await;
    assert_eq!(lit, ["ST.2"]);
    assert_eq!(step, "ST.2 — Daisy Walker is committing");
}

#[wasm_bindgen_test]
async fn the_performers_commit_lights_st2_and_names_the_performer() {
    let (lit, step) = ladder_at(&rolands_test(false).skip().commit(&[FEARLESS])).await;
    assert_eq!(lit, ["ST.2"]);
    assert_eq!(step, "ST.2 — Roland Banks is committing");
}

#[wasm_bindgen_test]
async fn the_window_after_st2_lights_st2_and_is_named() {
    let (lit, step) = ladder_at(&past_the_commits(false)).await;
    assert_eq!(lit, ["ST.2"]);
    assert_eq!(step, "Player window before the token is revealed");
}

#[wasm_bindgen_test]
async fn the_acknowledge_pause_lights_st6() {
    let session = past_the_commits(true).skip();
    assert_eq!(session.prompt().kind, InputKind::Confirm);
    let (lit, step) = ladder_at(&session).await;
    assert_eq!(lit, ["ST.6"]);
    assert_eq!(step, "ST.6 — Determine success/failure");
}

#[wasm_bindgen_test]
async fn the_result_order_pick_lights_st7() {
    let session = past_the_commits(true).skip().confirm();
    assert_eq!(
        session.prompt().prompt,
        "Choose which result of the skill test to apply next."
    );
    let (lit, step) = ladder_at(&session).await;
    assert_eq!(lit, ["ST.7"]);
    assert_eq!(step, "ST.7 — Apply skill test results");
}

/// Lucky!'s `when` cell is a reaction window inside ST.6, not a player window
/// of the test's own, so the ladder names the step and not the window.
#[wasm_bindgen_test]
async fn luckys_when_cell_lights_st6() {
    let session = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .skill(SkillKind::Willpower, 3)
                .resources(5)
                .hand([LUCKY]),
        )
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(ROLAND)
        .session()
        .test_skill(ROLAND, SkillKind::Willpower, 4)
        .commit(&[]);
    assert!(
        session
            .offered_labels()
            .iter()
            .any(|l| l.contains("Lucky!")),
        "{:?}",
        session.prompt()
    );
    let (lit, step) = ladder_at(&session).await;
    assert_eq!(lit, ["ST.6"]);
    assert_eq!(step, "ST.6 — Determine success/failure");
}
