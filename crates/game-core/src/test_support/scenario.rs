//! The scenario stager: seat a roster on a setup state and open the session.

use card_dsl::card_data::CardCode;

use crate::action::RosterEntry;
use crate::engine::{self, ApplyResult, EngineOutcome, Registries};
use crate::state::{GameState, LocationId};
use crate::test_support::TestSession;

/// Seat `roster` on `setup` and keep every opening hand: a seated start.
///
/// Seats through [`seat_to_mulligan`], keeps every investigator's hand at the
/// mulligan, and returns the session resting where the engine rests after it:
/// the sole investigator's turn menu, the lead's choice of who takes the first
/// turn, or a framework player window when a Fast play or free ability is
/// eligible there. The stager answers nothing past the mulligans.
///
/// `starting_location` is where every investigator begins, which seating
/// reveals. `None` leaves them unplaced, for a board with no location.
/// `lead` is the lead's index in `roster`, the first seat when `None`.
/// `setup` is any setup state, a scenario module's `setup()` or a
/// [`GameStateBuilder`](crate::state::GameStateBuilder) board. A test wanting
/// a fixed chaos bag or encounter deck sets it on `setup` first.
///
/// The session's [`events`](TestSession::events) start at the mulligans:
/// seating's own events are not in them. A test that reads those calls
/// [`seat_to_mulligan`].
///
/// # Panics
///
/// Panics as [`seat_to_mulligan`] does.
pub fn seat_roster(
    setup: GameState,
    starting_location: Option<LocationId>,
    roster: &[RosterEntry],
    registries: Registries,
    lead: Option<usize>,
) -> TestSession {
    let opened = seat_to_mulligan(setup, starting_location, roster, registries, lead);
    let mut session = TestSession::new(opened.state, registries);
    while session.state().current_mulligan().is_some() {
        session = session.choose_from_hand(&[]);
    }
    session
}

/// Seat `roster` on `setup` and stop at the first mulligan, for a test that
/// answers the mulligans itself or reads seating's events.
///
/// Takes what [`seat_roster`] takes, and returns what
/// [`seat_and_open`](engine::seat_and_open) returns.
///
/// # Panics
///
/// Panics if `starting_location` is not on the board, or if `seat_and_open`
/// rejects the roster, with its reason.
pub fn seat_to_mulligan(
    mut setup: GameState,
    starting_location: Option<LocationId>,
    roster: &[RosterEntry],
    registries: Registries,
    lead: Option<usize>,
) -> ApplyResult {
    if let Some(id) = starting_location {
        assert!(
            setup.locations.contains_key(&id),
            "seat_to_mulligan: starting location {id:?} is not on the board",
        );
    }
    setup.starting_location = starting_location;
    let opened = engine::seat_and_open(setup, roster, lead.unwrap_or(0), registries);
    if let EngineOutcome::Rejected { reason } = &opened.outcome {
        panic!("seat_to_mulligan: seat_and_open rejected the roster: {reason}");
    }
    opened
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
    use crate::state::{GameState, GameStateBuilder, InvestigatorId, LocationId};
    use crate::test_support::{
        self, location, roster_entry, seat_roster, seat_to_mulligan, BoardLookup as _,
        TEST_REGISTRIES,
    };

    const HERE: LocationId = LocationId(10);
    const ELSEWHERE: LocationId = LocationId(11);
    const FIRST: InvestigatorId = InvestigatorId(1);
    const SECOND: InvestigatorId = InvestigatorId(2);

    fn pair() -> Vec<RosterEntry> {
        [test_support::test_inv(1), test_support::test_inv(2)]
            .into_iter()
            .map(|investigator| roster_entry(investigator, vec![]))
            .collect()
    }

    /// Two unrevealed locations, so a test sees which one seating chose.
    fn board() -> GameState {
        GameStateBuilder::new()
            .with_location(location(HERE).unrevealed())
            .with_location(location(ELSEWHERE).unrevealed())
            .build()
    }

    /// Where each of the [`pair`] stands.
    fn standing(state: &GameState) -> [Option<LocationId>; 2] {
        [FIRST, SECOND].map(|id| state.investigators[&id].current_location)
    }

    #[test]
    fn a_seated_start_reveals_the_named_location_and_places_everyone_there() {
        let session = seat_roster(board(), Some(HERE), &pair(), TEST_REGISTRIES, None);

        let state = session.state();
        assert_eq!(standing(state), [Some(HERE); 2]);
        assert!(state.location(HERE).revealed);
        assert!(!state.location(ELSEWHERE).revealed);
    }

    #[test]
    fn a_start_to_the_mulligan_is_seated_with_the_first_hand_still_to_answer() {
        let opened = seat_to_mulligan(board(), Some(HERE), &pair(), TEST_REGISTRIES, None);

        assert_eq!(opened.state.current_mulligan(), Some(FIRST));
        assert_eq!(standing(&opened.state), [Some(HERE); 2]);
        assert!(opened.state.location(HERE).revealed);
        crate::assert_event!(opened.events, crate::event::Event::ScenarioStarted);
    }

    #[test]
    fn a_board_with_no_location_seats_everyone_unplaced() {
        let empty = GameStateBuilder::new().build();

        let session = seat_roster(empty, None, &pair(), TEST_REGISTRIES, None);

        assert_eq!(standing(session.state()), [None; 2]);
        session.choose_turn(FIRST).assert_at_turn_menu(FIRST);
    }

    #[test]
    #[should_panic(expected = "starting location LocationId(12) is not on the board")]
    fn a_starting_location_the_board_lacks_panics() {
        drop(seat_to_mulligan(
            board(),
            Some(LocationId(12)),
            &pair(),
            TEST_REGISTRIES,
            None,
        ));
    }

    #[test]
    fn a_second_lead_chooses_the_first_turn_once_every_hand_is_kept() {
        let session = seat_roster(board(), Some(HERE), &pair(), TEST_REGISTRIES, Some(1));

        assert_eq!(session.state().lead, Some(SECOND));
        assert_eq!(session.state().current_mulligan(), None, "every hand kept");
        assert_eq!(
            session.prompt().responder,
            Responder::Lead(SECOND),
            "the lead chooses who takes the first turn",
        );
        session.choose_turn(FIRST).assert_at_turn_menu(FIRST);
    }
}
