//! Where an in-flight skill test stands: [`SkillTestPosition::of`] at each
//! stop a real test rests at.
//!
//! Appendix II, *Skill Test Timing*
//! (`data/rules-reference/rules/Appendix_II_Timing_and_Gameplay.md`):
//! *"ST.1 Determine skill of test. Skill test of that type begins."* ·
//! *"\[free\] PLAYER WINDOW"* · *"ST.2 Commit cards from hand to skill test."*
//! · *"\[free\] PLAYER WINDOW"* · *"ST.3 Reveal chaos token."* … *"ST.6
//! Determine success/failure of skill test."* · *"ST.7 Apply skill test
//! results."* · *"ST.8 Skill test ends."*
//!
//! The running test is Roland's Willpower test against 3, with Daisy beside
//! him. Daisy commits Fearless 01067 (*"If this skill test is successful, heal
//! 1 horror."*) and Roland commits Guts 01089 (*"Max 1 committed per skill
//! test. If this test is successful, draw 1 card."*), so the success has two
//! ST.7 results to order. Roland has Hyperawareness 01034 in play, whose
//! `[fast]` abilities hold both player windows open (a window no one can play
//! in is skipped). Lucky! 01080 (*"Fast. Play when you would fail a skill
//! test."*) stops a failing test at ST.6's `when` cell.
//!
//! Runs against `cards::TEST_REGISTRIES`, since game-core's own registries
//! hold none of these cards.

use cards::TEST_REGISTRIES;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
    SkillTestPosition,
};
use game_core::test_support::{location, seat, TestSession};

const HYPERAWARENESS: &str = "01034";
const FEARLESS: &str = "01067";
const GUTS: &str = "01089";
const LUCKY: &str = "01080";

/// The investigator performing the test.
const ROLAND: InvestigatorId = InvestigatorId(1);
/// A helper at Roland's location.
const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(20);

/// Roland (willpower 3, Hyperawareness in play, Guts in hand) and Daisy
/// (Fearless in hand, 1 horror) at `HERE`, on Roland's open turn, with a lone
/// `Numeric(0)` in the bag. `interactive` sets the acknowledge pause.
fn board(interactive: bool) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .at(HERE)
                .skill(SkillKind::Willpower, 3)
                .resources(5)
                .in_play([HYPERAWARENESS])
                .hand([GUTS])
                .deck(["spare-1"]),
        )
        .with_seat(seat(2).at(HERE).hand([FEARLESS]).harm(0, 1))
        .with_location(location(HERE))
        .with_seating([ROLAND, DAISY])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(ROLAND)
        .session()
        .edit_state(|state| state.interactive_acknowledge = interactive)
}

/// Roland's Willpower test against 3, resting at the window after ST.1.
fn rolands_test(interactive: bool) -> TestSession {
    board(interactive).test_skill(ROLAND, SkillKind::Willpower, 3)
}

/// [`rolands_test`] past both commits, resting at the window after ST.2.
fn past_the_commits(interactive: bool) -> TestSession {
    rolands_test(interactive)
        .skip()
        .commit(&[FEARLESS])
        .commit(&[GUTS])
}

fn position(session: &TestSession) -> Option<SkillTestPosition> {
    SkillTestPosition::of(session.state())
}

#[test]
fn with_no_test_in_flight_there_is_no_position() {
    assert_eq!(position(&board(false)), None);
}

#[test]
fn the_window_after_st1_is_named() {
    let session = rolands_test(false);
    assert_eq!(
        position(&session),
        Some(SkillTestPosition::WindowBeforeCommits),
        "{:?}",
        session.prompt()
    );
    assert_eq!(SkillTestPosition::WindowBeforeCommits.step(), 1);
}

#[test]
fn a_helpers_commit_is_st2() {
    let session = rolands_test(false).skip();
    assert_eq!(
        session.prompt().responder,
        game_core::engine::Responder::Investigator(DAISY)
    );
    assert_eq!(position(&session), Some(SkillTestPosition::CommitCards));
}

#[test]
fn the_performers_commit_is_st2() {
    let session = rolands_test(false).skip().commit(&[FEARLESS]);
    assert_eq!(
        session.prompt().responder,
        game_core::engine::Responder::Investigator(ROLAND)
    );
    assert_eq!(position(&session), Some(SkillTestPosition::CommitCards));
    assert_eq!(SkillTestPosition::CommitCards.step(), 2);
}

#[test]
fn the_window_after_st2_is_named() {
    let session = past_the_commits(false);
    assert_eq!(
        position(&session),
        Some(SkillTestPosition::WindowBeforeToken),
        "{:?}",
        session.prompt()
    );
    assert_eq!(SkillTestPosition::WindowBeforeToken.step(), 2);
}

#[test]
fn the_acknowledge_pause_is_st6() {
    let session = past_the_commits(true).skip();
    assert_eq!(
        session.prompt().kind,
        game_core::engine::InputKind::Confirm,
        "{:?}",
        session.prompt()
    );
    assert_eq!(position(&session), Some(SkillTestPosition::DetermineResult));
    assert_eq!(SkillTestPosition::DetermineResult.step(), 6);
}

#[test]
fn the_result_order_pick_is_st7() {
    let session = past_the_commits(true).skip().confirm();
    assert_eq!(
        session.prompt().prompt,
        "Choose which result of the skill test to apply next.",
    );
    assert_eq!(position(&session), Some(SkillTestPosition::ApplyResults));
    assert_eq!(SkillTestPosition::ApplyResults.step(), 7);
}

/// Lucky!'s `when` cell: willpower 3 against 4 on a `Numeric(0)` would fail,
/// and the test waits on whether Roland plays it.
#[test]
fn luckys_when_cell_is_st6() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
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
    assert_eq!(position(&session), Some(SkillTestPosition::DetermineResult));
}
