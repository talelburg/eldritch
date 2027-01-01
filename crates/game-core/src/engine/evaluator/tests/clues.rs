use super::*;
use crate::{assert_event_count, assert_event_sequence};

/// Investigator 1 holding `held` clues at [`HERE`], which has 1, on their turn.
fn holding(held: u8) -> TestSession {
    bare_board()
        .with_location(location(HERE).clues(1))
        .with_seat(seat(1).at(HERE).clues(held))
        .open_turn(INV)
        .session()
}

fn clues(session: &TestSession) -> (u8, u8) {
    (
        session.state().investigators[&INV].clues,
        session.state().locations[&HERE].clues,
    )
}

/// [`effect_can_change_state`] for `effect` on the session's board.
fn can_change(session: &TestSession, effect: &Effect) -> bool {
    effect_can_change_state(session.state(), TEST_REGISTRIES.cards, &ctx(), effect)
}

#[test]
fn gaining_clues_takes_them_from_the_token_pool_and_is_no_discovery() {
    let gain = dsl::gain_clues(InvestigatorTarget::You, 2);
    let session = holding(1);
    assert!(can_change(&session, &gain));

    let session = session.resolve(INV, &gain);
    session.assert_at_turn_menu(INV);
    assert_eq!(clues(&session), (3, 1), "the location keeps its clue");
    assert_event!(
        session.events(),
        Event::CluesGained {
            investigator: INV,
            count: 2
        }
    );
    assert_no_event!(session.events(), Event::CluesDiscovered { .. });
    assert_no_event!(session.events(), Event::LocationCluesChanged { .. });
}

#[test]
fn a_chosen_investigator_gains_the_clues() {
    let other = InvestigatorId(2);
    let session = bare_board()
        .with_location(location(HERE))
        .with_seat(seat(1).at(HERE))
        .with_seat(seat(2).at(HERE))
        .open_turn(INV)
        .session();
    let at = session.state().investigator_card(other);
    let session = session
        .resolve(
            INV,
            &dsl::gain_clues(
                InvestigatorTarget::Chosen(Choose {
                    scope: LocationSet::Here,
                }),
                1,
            ),
        )
        .pick(at);
    assert_eq!(session.state().investigators[&other].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 0);
}

/// One placement of 2, with one event for each thing that changed.
#[test]
fn placing_clues_moves_them_to_your_location_at_once() {
    let session = holding(3).resolve(INV, &dsl::place_clues(2u8));
    session.assert_at_turn_menu(INV);
    assert_eq!(clues(&session), (1, 3));
    assert_event_sequence!(
        session.events(),
        Event::CluesPlaced {
            investigator: INV,
            location: HERE,
            count: 2
        },
        Event::LocationCluesChanged {
            location: HERE,
            new_count: 3
        },
    );
    assert_event_count!(session.events(), 1, Event::CluesPlaced { .. });
    assert_no_event!(session.events(), Event::CluesSpent { .. });
}

#[test]
fn asked_for_more_clues_than_you_have_you_place_what_you_have() {
    let place = dsl::place_clues(3u8);
    let session = holding(2);
    assert!(can_change(&session, &place));

    let session = session.resolve(INV, &place);
    assert_eq!(clues(&session), (0, 3));
    assert_event!(session.events(), Event::CluesPlaced { count: 2, .. });
}

/// *"place all your clues on your location"* (The Midnight Masks 01120).
#[test]
fn the_count_can_be_the_clues_you_have() {
    let all = dsl::place_clues(IntExpr::Count(Quantity::CluesOnController));
    let session = holding(4).resolve(INV, &all);
    assert_eq!(clues(&session), (0, 5));
}

#[test]
fn placing_does_nothing_with_no_count_no_clues_or_no_location() {
    let nowhere = at_turn_menu(seat(1).clues(2)).session();
    for (session, count) in [(holding(2), 0u8), (holding(0), 1), (nowhere, 1)] {
        let place = dsl::place_clues(count);
        assert!(!can_change(&session, &place));

        let before = session.state().investigators[&INV].clues;
        let session = session.resolve(INV, &place);
        session.assert_at_turn_menu(INV);
        assert_eq!(session.state().investigators[&INV].clues, before);
        assert_no_event!(session.events(), Event::CluesPlaced { .. });
        assert_no_event!(session.events(), Event::LocationCluesChanged { .. });
    }
}

#[test]
fn spending_clues_returns_them_to_the_token_pool() {
    let spend = dsl::spend_clues(2);
    let session = holding(3);
    assert!(can_change(&session, &spend));

    let session = session.resolve(INV, &spend);
    session.assert_at_turn_menu(INV);
    assert_eq!(clues(&session), (1, 1));
    assert_event!(
        session.events(),
        Event::CluesSpent {
            investigator: INV,
            count: 2
        }
    );
    assert_no_event!(session.events(), Event::CluesPlaced { .. });
}

#[test]
fn spending_is_all_or_nothing() {
    for (held, count) in [(1, 2), (2, 0)] {
        let spend = dsl::spend_clues(count);
        let session = holding(held);
        assert!(!can_change(&session, &spend));

        let session = session.resolve(INV, &spend);
        session.assert_at_turn_menu(INV);
        assert_eq!(clues(&session), (held, 1));
        assert_no_event!(session.events(), Event::CluesSpent { .. });
    }
}

#[test]
fn gaining_no_clues_does_nothing() {
    let gain = dsl::gain_clues(InvestigatorTarget::You, 0);
    let session = holding(1);
    assert!(!can_change(&session, &gain));
    let session = session.resolve(INV, &gain);
    assert_eq!(clues(&session), (1, 1));
    assert_no_event!(session.events(), Event::CluesGained { .. });
}

#[test]
fn gaining_surge_is_rejected_with_no_encounter_card_resolving() {
    let session = holding(1).resolve(INV, &dsl::gain_surge());
    session.expect_rejected();
}
