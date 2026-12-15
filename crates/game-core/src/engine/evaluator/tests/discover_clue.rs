use super::*;
use crate::engine::enumerate::TurnAction;
use crate::state::{ChaosBag, ChaosToken};
use crate::test_support::{TestSession, TEST_REGISTRIES};

const INV: InvestigatorId = InvestigatorId(1);

/// Investigator 1's open turn at [`HERE`], which holds `clues`.
fn turn_with_clues_here(clues: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(clues))
        .with_seat(seat(1).at(HERE))
        .open_turn(INV)
        .session()
}

/// Investigator 1's open turn between locations, with a bag to draw from.
fn turn_between_locations() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1)) // current_location = None
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

#[test]
fn discover_clue_moves_one_clue_from_location_to_controller() {
    let session =
        turn_with_clues_here(3).resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 1));

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 1);
    assert_event!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV
    );
    assert_event!(
        session.events(),
        Event::LocationCluesChanged { location, new_count: 2 } if *location == HERE
    );
}

#[test]
fn discover_clue_with_no_interrupt_discovers_normally() {
    // The game-core test registry serves no abilities for the board → the
    // interrupt scan finds nothing → discovery proceeds unchanged. This pins
    // the seam's "fall through" path.
    let session =
        turn_with_clues_here(3).resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 1));

    session.assert_at_turn_menu(INV);
    assert!(
        session.state().open_windows().is_empty(),
        "no before-discover window opens without an interrupt"
    );
    assert_eq!(session.state().locations[&HERE].clues, 2);
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

#[test]
fn discover_clue_caps_at_location_clue_count() {
    // Card asks for 3 clues but the location only has 1 — take
    // what's there, no error.
    let session =
        turn_with_clues_here(1).resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 3));

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 0);
    assert_eq!(session.state().investigators[&INV].clues, 1);
    assert_event!(
        session.events(),
        Event::CluePlaced {
            investigator: _,
            count: 1
        }
    );
}

#[test]
fn discover_clue_on_empty_location_is_a_silent_noop() {
    // Per the rulebook: a discover-clue effect against an empty
    // location is a no-op, not a rejection.
    let session =
        turn_with_clues_here(0).resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 1));

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 0);
    assert_eq!(session.state().investigators[&INV].clues, 0);
    assert_no_event!(session.events(), Event::CluePlaced { .. });
}

#[test]
fn discover_clue_rejects_when_controller_is_between_locations() {
    // "You" has no current_location — LocationTarget::
    // YourLocation can't resolve.
    turn_between_locations()
        .assert_rejects(|s| s.resolve(INV, &dsl::discover_clue(LocationTarget::YourLocation, 1)));
}

#[test]
fn discover_clue_tested_location_resolves_to_in_flight_test_location() {
    // LocationTarget::TestedLocation reads the in-flight test's
    // tested_location, regardless of where the controller currently is.
    // Investigator 1 investigates `tested`; investigator 2, standing
    // *elsewhere*, resolves the discover, and it lands at the tested
    // location.
    let tested = LocationId(20);
    let elsewhere = LocationId(30);
    let other = InvestigatorId(2);

    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(tested).clues(2))
        .with_location(location(elsewhere))
        .with_seat(seat(1).at(tested))
        .with_seat(seat(2).at(elsewhere))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Investigate { investigator: INV })
        .resolve(
            other,
            &dsl::discover_clue(LocationTarget::TestedLocation, 1),
        );

    assert_eq!(session.state().locations[&tested].clues, 1);
    assert_eq!(session.state().locations[&elsewhere].clues, 0);
    assert_eq!(session.state().investigators[&other].clues, 1);
}

#[test]
fn tested_location_rejects_without_in_flight_test() {
    // No in-flight skill test → TestedLocation can't resolve.
    turn_with_clues_here(1)
        .assert_rejects(|s| s.resolve(INV, &dsl::discover_clue(LocationTarget::TestedLocation, 1)));
}

#[test]
fn tested_location_rejects_when_test_has_no_location_snapshot() {
    // In-flight test exists but tested_location is None: a plain skill
    // test started while between locations.
    let session = turn_between_locations().test_skill(INV, SkillKind::Willpower, 2);
    assert_eq!(
        session
            .state()
            .current_skill_test()
            .unwrap()
            .tested_location,
        None
    );

    session
        .assert_rejects(|s| s.resolve(INV, &dsl::discover_clue(LocationTarget::TestedLocation, 1)));
}
