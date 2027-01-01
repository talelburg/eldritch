//! End-to-end test that Deduction (01039):
//! 1. Contributes 1 intellect icon when committed to a skill test.
//! 2. Raises the Investigate follow-up's **single** discovery to 2 clues
//!    at the tested location on a successful Investigate — one discovery
//!    of 2, not two of 1 (see the **Discovery** entry in `GLOSSARY.md`).
//! 3. Discovers no clues on a failed Investigate.
//! 4. Does not raise the count on a non-Investigate skill test.
//!
//! The commit-time icon and the discovery-count bonus are both driven
//! end-to-end with the real card and real registry.

use card_dsl::card_data::CardCode;
use cards::impls::deduction;
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::ApplyResult;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{self, seat, TestSession};
use game_core::{assert_event, assert_event_count, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// The investigator at `HERE` holding Deduction, `initial_clues` clues there
/// at shroud `shroud`, on their turn against a single-`Numeric(0)` chaos bag.
fn board_with_deduction(initial_clues: u8, shroud: u8) -> TestSession {
    let location = test_support::location(HERE)
        .shroud(shroud)
        .clues(initial_clues);
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([deduction::CODE]))
        .with_location(location)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

/// Investigate at `HERE`, committing `commits`; the investigation resolves
/// and play is back at the turn menu.
fn investigate_committing(session: TestSession, commits: &[CardCode]) -> ApplyResult {
    let session = session
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(commits);
    session.assert_at_turn_menu(INV);
    session.finish()
}

fn drive_committing_deduction(session: TestSession) -> ApplyResult {
    investigate_committing(session, &[deduction::CODE])
}

/// Regression for #471: Deduction raises the one discovery to 2 clues rather
/// than spawning a second discovery of 1.
#[test]
fn investigate_with_committed_deduction_succeeds_at_shroud_4_via_intellect_icon() {
    // 3 intellect + 0 (token) + 1 (Deduction's intellect icon) = 4 vs
    // shroud 4 → succeed by 0. **One** discovery of 2 clues: the
    // Investigate follow-up's own discovery, its count raised from 1
    // to 2 by the `bonus_clues_discovered` accumulator Deduction
    // populates as a result modifier. Location ends with 0 of 2 clues;
    // controller carries 2.
    //
    // The event *count* is the whole point of this assertion — final
    // clue totals cannot tell one discovery of 2 from two of 1, and
    // that difference is what Cover Up 01007 keys off.
    let session = board_with_deduction(2, 4);
    let result = drive_committing_deduction(session);

    assert_event!(
        result.events,
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Intellect, margin: 0, .. }
            if *investigator == INV
    );
    // Deduction discards after the test.
    let inv = &result.state.investigators[&INV];
    assert_eq!(inv.discard, vec![deduction::CODE]);
    assert!(inv.hand.is_empty());
    assert_eq!(result.state.locations[&HERE].clues, 0);
    assert_eq!(inv.clues, 2);
    assert_event_count!(result.events, 1, Event::CluesDiscovered { .. });
    assert_event!(
        result.events,
        Event::CluesDiscovered { investigator, count: 2 } if *investigator == INV
    );
}

#[test]
fn deduction_discovers_only_one_additional_clue() {
    // Three clues, so the location doesn't cap the discovery: 1 + 1 of them.
    let result = drive_committing_deduction(board_with_deduction(3, 4));

    assert_eq!(result.state.investigators[&INV].clues, 2);
    assert_eq!(result.state.locations[&HERE].clues, 1);
}

#[test]
fn deduction_at_a_one_clue_location_discovers_exactly_one() {
    // Deduction "doesn’t allow you to discover clues that aren’t at that
    // location. If your location has 1 clue at it, you can only discover 1
    // clue at most when you investigate it" (Cover Up's ruling,
    // <https://arkhamdb.com/card/01007>). The
    // combined count of 2 is capped to the location's 1 clue **at emission**,
    // so the single discovery reports the number actually taken.
    let session = board_with_deduction(1, 4);
    let result = drive_committing_deduction(session);

    assert_eq!(result.state.locations[&HERE].clues, 0);
    assert_eq!(result.state.investigators[&INV].clues, 1);
    assert_event_count!(result.events, 1, Event::CluesDiscovered { .. });
    assert_event!(
        result.events,
        Event::CluesDiscovered { investigator, count: 1 } if *investigator == INV
    );
}

#[test]
fn failed_investigate_discovers_no_clues() {
    // Shroud 99 — even with Deduction's 1 intellect icon, 3 + 0 + 1 = 4
    // << 99 → fail by 95. Deduction's modifier is gated on success, so it
    // never applies, and the Investigate follow-up discovers nothing.
    let session = board_with_deduction(2, 99);
    let result = drive_committing_deduction(session);

    assert_event!(
        result.events,
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, by: 95, .. }
            if *investigator == INV
    );
    // Deduction still discards on a failed test (committed cards
    // discard regardless of outcome).
    assert_eq!(
        result.state.investigators[&INV].discard,
        vec![deduction::CODE],
    );
    // Location's clues unchanged, controller has none.
    assert_eq!(result.state.locations[&HERE].clues, 2);
    assert_eq!(result.state.investigators[&INV].clues, 0);
    assert_no_event!(result.events, Event::CluesDiscovered { .. });
}

#[test]
fn non_investigate_test_does_not_fire_deductions_bonus() {
    // A bare plain skill test is `SkillTestKind::Plain`. Deduction's
    // bonus is gated to Investigate, so even though the test succeeds
    // with Deduction's icon contributing to the total, the bonus must
    // not fire.
    //
    // 3 + 0 + 1 = 4 vs difficulty 4 → succeed by 0. Location keeps
    // its clue (no action follow-up either — a bare plain test's
    // follow-up is `None`).
    let session = board_with_deduction(1, 4);
    let session = session
        .test_skill(INV, SkillKind::Intellect, 4)
        .commit(&[deduction::CODE]);
    session.assert_at_turn_menu(INV);
    let result = session.finish();

    assert_event!(
        result.events,
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Intellect, margin: 0, .. }
            if *investigator == INV
    );
    assert_eq!(result.state.locations[&HERE].clues, 1);
    assert_eq!(result.state.investigators[&INV].clues, 0);
    assert_no_event!(result.events, Event::CluesDiscovered { .. });
}

#[test]
fn uncommitted_deduction_does_not_fire_its_bonus() {
    // Deduction in hand but not committed → no icon contribution, no
    // bonus. 3 + 0 < 4 → fail by 1, hand unchanged.
    let session = board_with_deduction(1, 4);
    let result = investigate_committing(session, &[]);

    assert_event!(
        result.events,
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, by: 1, .. }
            if *investigator == INV
    );
    assert_eq!(
        result.state.investigators[&INV].hand,
        vec![deduction::CODE],
        "uncommitted card stays in hand",
    );
    assert_eq!(result.state.locations[&HERE].clues, 1);
    assert_eq!(result.state.investigators[&INV].clues, 0);
}
