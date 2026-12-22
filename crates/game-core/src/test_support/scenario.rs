//! Seated starts: a game from its creation inputs, and a roster seated on a
//! board the test staged.

use card_dsl::card_data::CardCode;

use crate::action::RosterEntry;
use crate::creation::{CreationInputs, StartRefusal};
use crate::engine::{self, ApplyResult, EngineOutcome, Registries, StartingBoard};
use crate::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use crate::state::{CampaignRecord, ChaosBag, Difficulty, GameState, LocationId};
use crate::test_support::TestSession;

/// The id of the stock scenario, whose setup does nothing: the scenario a test
/// of seating or the mulligans starts, through [`stock_inputs`].
pub const STOCK_SCENARIO: &str = "_TEST_SCENARIO";

/// A module that does nothing and carries nothing. A mock scenario names the
/// fields its test is about and takes the rest from here:
/// `ScenarioModule { setup, ..NO_OP_MODULE }`.
pub const NO_OP_MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: |_| EngineOutcome::Done,
    resolution: |_, _| EngineOutcome::Done,
    layout: &[],
    map_cells: &[],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};

static STOCK_MODULE: ScenarioModule = NO_OP_MODULE;

/// The scenario registry of the kernel's test registries: [`STOCK_SCENARIO`]
/// and no other.
pub const TEST_SCENARIOS: ScenarioRegistry = ScenarioRegistry {
    module_for: |id| (id.as_str() == STOCK_SCENARIO).then_some(&STOCK_MODULE),
};

/// The creation inputs that start [`STOCK_SCENARIO`] with `roster`: seed 0, the
/// first seat leading, the acknowledge flag off, no weakness left over, and a
/// new Standard campaign whose chaos bag is empty.
///
/// A test names what it is about and takes the rest from here:
/// `CreationInputs { seed: 42, ..stock_inputs(roster) }`.
pub fn stock_inputs(roster: Vec<RosterEntry>) -> CreationInputs {
    CreationInputs {
        scenario_id: ScenarioId::new(STOCK_SCENARIO),
        seed: 0,
        roster,
        lead: 0,
        interactive_acknowledge: false,
        campaign_record: CampaignRecord::new(Difficulty::Standard, ChaosBag::new([])),
        remaining_weakness_pool: Vec::new(),
    }
}

/// Start a game from `inputs` and keep every opening hand.
///
/// The session rests where the engine rests after the mulligans: past setup, or
/// with [`CreationInputs::interactive_acknowledge`] on, at the lead's prompt to
/// start it, which [`confirm`](TestSession::confirm) answers. Its
/// [`events`](TestSession::events) start at them. A test that answers the
/// mulligans itself, or reads the start's own events, calls
/// [`start_game`](engine::start_game).
///
/// # Panics
///
/// Panics if the start is refused, with the refusal.
pub fn start_keeping_hands(inputs: &CreationInputs, registries: Registries) -> TestSession {
    let started = engine::start_game(inputs, registries)
        .unwrap_or_else(|refusal| panic!("start_keeping_hands: {refusal}"));
    keep_every_hand(started.state, registries)
}

/// Why starting a game from `inputs` under `registries` is refused for its
/// roster: the reason of a [`StartRefusal::Seating`].
///
/// # Panics
///
/// Panics if the game starts, or is refused for anything else.
#[track_caller]
pub fn seating_refusal(inputs: &CreationInputs, registries: Registries) -> String {
    match engine::start_game(inputs, registries) {
        Err(StartRefusal::Seating(reason)) => reason,
        other => panic!("seating_refusal: expected the roster refused, got {other:?}"),
    }
}

/// Answer every mulligan `state` is waiting on by keeping the hand.
fn keep_every_hand(state: GameState, registries: Registries) -> TestSession {
    let mut session = TestSession::new(state, registries);
    while session.state().current_mulligan().is_some() {
        session = session.choose_from_hand(&[]);
    }
    session
}

/// Seat `roster` on the staged board `setup` and keep every opening hand: a
/// staged seated start. A test of a scenario, or of seating itself, starts from
/// inputs instead ([`start_keeping_hands`]).
///
/// Seats through [`seat_to_mulligan`], keeps every investigator's hand at the
/// mulligan, and returns the session resting where the engine rests after it:
/// the sole investigator's turn menu, the lead's choice of who takes the first
/// turn, or a framework player window when a Fast play or free ability is
/// eligible there. The stager answers nothing past the mulligans.
///
/// `starting_location` is where every investigator begins, which seating
/// reveals. `None` leaves them unplaced, for a board with no location. An enemy
/// staged there stays unengaged, unless the test staged it engaged: only a
/// scenario's setup engages the ready enemies where everyone begins
/// ([`SetupCx::start_investigators_at`](crate::engine::SetupCx::start_investigators_at)).
/// `lead` is the lead's index in `roster`, the first seat when `None`.
/// `setup` is a [`GameStateBuilder`](crate::state::GameStateBuilder) board. A
/// test wanting a fixed chaos bag or encounter deck sets it on `setup` first.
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
    keep_every_hand(opened.state, registries)
}

/// Seat `roster` on `setup` and stop at the first mulligan, for a test that
/// answers the mulligans itself or reads seating's events.
///
/// Takes what [`seat_roster`] takes, and returns what
/// [`start_game`](engine::start_game) returns.
///
/// # Panics
///
/// Panics if `starting_location` is not on the board, or if the engine rejects
/// the roster, with its reason.
pub fn seat_to_mulligan(
    setup: GameState,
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
    let board = StartingBoard::Staged { starting_location };
    let opened = engine::seat_and_open(setup, roster, lead.unwrap_or(0), board, registries);
    if let EngineOutcome::Rejected { reason } = &opened.outcome {
        panic!("seat_to_mulligan: the engine rejected the roster: {reason}");
    }
    opened
}

/// A roster entry seating `investigator` with `deck`.
pub fn roster_entry(investigator: impl Into<CardCode>, deck: Vec<CardCode>) -> RosterEntry {
    RosterEntry {
        investigator: investigator.into(),
        deck,
    }
}

#[cfg(test)]
mod tests {
    use crate::action::RosterEntry;
    use crate::engine::Responder;
    use crate::event::Event;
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
        crate::assert_event!(opened.events, Event::ScenarioStarted);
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
