//! Magnifying Glass 01030's +1 intellect applies while its controller
//! investigates, and neither to a bare intellect test nor to another
//! investigator.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::event::Event;
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, TestSession};

const MAGNIFYING_GLASS: &str = "01030";

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, at the same location.
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(101);

const PLAY_MAGNIFYING_GLASS: TurnAction = TurnAction::PlayCard {
    investigator: INV,
    source: PlaySource::Hand(0),
};

/// A session at the controller's turn menu, with Magnifying Glass in hand,
/// placed at a 4-shroud location with a clue, and a single-Numeric(0) chaos
/// bag so the token modifier is always 0. Skill defaults (3 intellect) plus
/// the card's bonus (when in play) cleanly cross / miss difficulty 4 depending
/// on whether the bonus applies.
fn mg_in_hand() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).shroud(4).clues(1))
        .with_seat(seat(1).at(HERE).hand([MAGNIFYING_GLASS]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

#[test]
fn investigate_succeeds_at_shroud_4_after_playing_magnifying_glass() {
    // 3 intellect + 1 (Magnifying Glass) + 0 (token) = 4 vs shroud 4 → succeed by 0.
    let after_play = mg_in_hand().take(&PLAY_MAGNIFYING_GLASS);
    after_play.assert_at_turn_menu(INV);
    assert_eq!(
        after_play.state().investigators[&INV].cards_in_play[0].code,
        CardCode::new(MAGNIFYING_GLASS),
    );

    let session = after_play
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.finish().events,
        Event::SkillTestSucceeded { investigator, skill: SkillKind::Intellect, margin: 0, .. }
            if *investigator == INV
    );
}

#[test]
fn investigate_fails_at_shroud_4_without_magnifying_glass_in_play() {
    // Same setup minus the card in play — 3 + 0 < 4 → fail by 1.
    let session = mg_in_hand();
    assert!(session.state().investigators[&INV].cards_in_play.is_empty());

    // Magnifying Glass is Fast and still in hand, so the test's player windows
    // offer it, before the commit window and after it, and so does the turn's
    // player window once the action has resolved (step 2.2.1); pass on each.
    let session = session
        .take(&TurnAction::Investigate { investigator: INV })
        .skip()
        .commit(&[])
        .skip()
        .skip();
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, by: 1, .. }
            if *investigator == INV
    );
}

#[test]
fn bare_intellect_test_unaffected_by_magnifying_glass_in_play() {
    // The bonus is gated to `SkillTestKind::Investigate`. A bare
    // intellect test (e.g. a treachery testing intellect) goes
    // through a plain skill test (`SkillTestKind::Plain`) —
    // the Magnifying Glass contribution must NOT apply. 3 + 0 < 4
    // → fail by 1, even with the card in play.
    let after_play = mg_in_hand().take(&PLAY_MAGNIFYING_GLASS);
    after_play.assert_at_turn_menu(INV);

    let session = after_play
        .test_skill(INV, SkillKind::Intellect, 4)
        .commit(&[]);
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.finish().events,
        Event::SkillTestFailed { investigator, skill: SkillKind::Intellect, by: 1, .. }
            if *investigator == INV
    );
}

/// *"You get +1 \[intellect\] while investigating."*: "you" is its controller.
/// Another investigator's intellect 3 at the same shroud-4 location fails by 1.
#[test]
fn another_investigator_at_the_location_gets_no_intellect() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).shroud(4).clues(1))
        .with_seat(seat(1).at(HERE).in_play([MAGNIFYING_GLASS]))
        .with_seat(seat(2).at(HERE))
        .with_seating([INV, OTHER])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(OTHER)
        .session()
        .take(&TurnAction::Investigate {
            investigator: OTHER,
        })
        .commit(&[]);
    session.assert_at_turn_menu(OTHER);
    assert_event!(
        session.events(),
        Event::SkillTestFailed { investigator, by: 1, .. } if *investigator == OTHER
    );
}
