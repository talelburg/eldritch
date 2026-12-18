//! The scenario stager: seat a roster on a setup state and open the session.

use card_dsl::card_data::CardCode;

use crate::action::RosterEntry;
use crate::engine::{self, EngineOutcome, Registries};
use crate::state::GameState;
use crate::test_support::TestSession;

/// Seat `roster` on `setup` and keep every opening hand: a seated start.
///
/// Seats through [`seat_and_open`](engine::seat_and_open), keeps every
/// investigator's hand at the mulligan, and returns the session resting where
/// the engine rests after it: the sole investigator's turn menu, the lead's
/// choice of who takes the first turn, or a framework player window when a
/// Fast play or free ability is eligible there. The stager answers nothing
/// past the mulligans.
///
/// `lead` is the lead's index in `roster`, the first seat when `None`.
/// `setup` is any setup state, a scenario module's `setup()` or a
/// [`GameStateBuilder`](crate::state::GameStateBuilder) board with a starting
/// location. The stager changes nothing about it: a test wanting a fixed chaos
/// bag or encounter deck sets it on `setup` first.
///
/// The session's [`events`](TestSession::events) start at the mulligans:
/// `seat_and_open`'s own events are not in them. A test about seating itself
/// calls `seat_and_open` directly.
///
/// # Panics
///
/// Panics if `seat_and_open` rejects the roster, with its reason.
pub fn seat_roster(
    setup: GameState,
    roster: &[RosterEntry],
    registries: Registries,
    lead: Option<usize>,
) -> TestSession {
    let opened = engine::seat_and_open(setup, roster, lead.unwrap_or(0), registries);
    if let EngineOutcome::Rejected { reason } = &opened.outcome {
        panic!("seat_roster: seat_and_open rejected the roster: {reason}");
    }
    let mut session = TestSession::new(opened.state, registries);
    while session.state().current_mulligan().is_some() {
        session = session.choose_from_hand(&[]);
    }
    session
}

/// A roster entry seating `investigator` with `deck` and no random basic
/// weaknesses, the shape most rosters a test hands [`seat_roster`] or
/// [`seat_and_open`](engine::seat_and_open) take.
pub fn roster_entry(investigator: impl Into<CardCode>, deck: Vec<CardCode>) -> RosterEntry {
    RosterEntry {
        investigator: investigator.into(),
        deck,
        random_basic_weaknesses: 0,
    }
}

#[cfg(test)]
mod tests {
    use crate::action::RosterEntry;
    use crate::engine::Responder;
    use crate::state::{GameStateBuilder, InvestigatorId, LocationId};
    use crate::test_support::{self, location, roster_entry, seat_roster, TEST_REGISTRIES};

    const HERE: LocationId = LocationId(10);

    #[test]
    fn a_second_lead_chooses_the_first_turn_once_every_hand_is_kept() {
        let setup = GameStateBuilder::new()
            .with_location(location(HERE))
            .with_starting_location(HERE)
            .build();
        let roster: Vec<RosterEntry> = [test_support::test_inv(1), test_support::test_inv(2)]
            .into_iter()
            .map(|investigator| roster_entry(investigator, vec![]))
            .collect();

        let session = seat_roster(setup, &roster, TEST_REGISTRIES, Some(1));

        let second = InvestigatorId(2);
        assert_eq!(session.state().lead, Some(second));
        assert_eq!(session.state().current_mulligan(), None, "every hand kept");
        assert_eq!(
            session.prompt().responder,
            Responder::Lead(second),
            "the lead chooses who takes the first turn",
        );
        let first = InvestigatorId(1);
        session.choose_turn(first).assert_at_turn_menu(first);
    }
}
