//! Northside 01134, played on the real corpus: *"\[action\] Spend 5 resources:
//! Gain 2 clues from the token pool. (Group limit once per game.)"*

use cards::impls::{cover_up, northside};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{clues, location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event, assert_no_event};

const A: InvestigatorId = InvestigatorId(1);
const B: InvestigatorId = InvestigatorId(2);
const NORTHSIDE: LocationId = LocationId(1);

/// `a` and a second investigator with 5 resources at Northside, which has 1
/// clue on it, on `a`'s turn with 3 actions.
fn at_northside(a: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(a.at(NORTHSIDE).actions(3))
        .with_seat(seat(B.0).at(NORTHSIDE).resources(5))
        .with_location(location(NORTHSIDE).as_card(northside::CODE).clues(1))
        .open_turn(A)
        .session()
}

fn bribe(investigator: InvestigatorId) -> TurnAction {
    TurnAction::ActivateAbility {
        investigator,
        source: AbilitySource::Location(NORTHSIDE),
        address: AbilityAddress::Printed(0),
    }
}

fn offered(session: &TestSession, investigator: InvestigatorId) -> bool {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards).contains(&bribe(investigator))
}

#[test]
fn five_resources_and_an_action_gain_two_clues() {
    let session = at_northside(seat(A.0).resources(6)).take(&bribe(A));
    session.assert_at_turn_menu(A);
    let inv = &session.state().investigators[&A];
    assert_eq!((inv.clues, inv.resources), (2, 1));
    assert_eq!(inv.actions_remaining, 2);
    assert_eq!(
        session.state().location(NORTHSIDE).clues,
        1,
        "the clues came from the token pool"
    );
    assert_event!(session.events(), Event::CluesGained { count: 2, .. });
}

#[test]
fn it_is_not_offered_with_four_resources() {
    assert!(offered(&at_northside(seat(A.0).resources(5)), A));
    assert!(!offered(&at_northside(seat(A.0).resources(4)), A));
}

/// *"no other investigator may trigger that ability during that game"*
/// (`glossary/Limits_and_Maximums.md`)
#[test]
fn once_used_it_is_gone_for_everyone() {
    let unused = at_northside(seat(A.0).resources(10)).take(&TurnAction::EndTurn);
    unused.assert_at_turn_menu(B);
    assert!(offered(&unused, B));

    let session = at_northside(seat(A.0).resources(10)).take(&bribe(A));
    assert!(!offered(&session, A));
    let session = session.take(&TurnAction::EndTurn);
    session.assert_at_turn_menu(B);
    assert!(!offered(&session, B));
}

/// Cover Up 01007: *"\[reaction\] When you would discover 1 or more clues at
/// your location: Discard that many clues from Cover Up instead."*
#[test]
fn cover_up_is_not_offered_because_nothing_is_discovered() {
    let session = at_northside(
        seat(A.0)
            .resources(5)
            .threat_area([(cover_up::CODE, clues(3))]),
    )
    .take(&bribe(A));
    session.assert_at_turn_menu(A);
    assert_eq!(session.state().investigators[&A].clues, 2);
    assert_eq!(session.state().card_in_play(A, cover_up::CODE).clues, 3);
    assert_no_event!(session.events(), Event::CluesDiscovered { .. });
}
