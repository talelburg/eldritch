//! The Gathering played by the playout driver: seeded uniform answers from the
//! opening, at 1, 2 and 4 seats, with the engine's standing promises checked
//! after every apply and once per game (see `game_core::test_support::play`).
//!
//! Each seed chooses who sits down (distinct default-deck investigators, each
//! with a random basic weakness), the game's own `rng` seed, and the driver's
//! answers, from three separate streams. The registries are the production
//! pair, as the server's, because `scenarios::TEST_REGISTRIES` has no weakness
//! pool to draw a random basic weakness from.
//!
//! One `#[test]` per (start, seat count) cell, so the cells run in parallel.
//! The seed list is sized to about 10 s of CI's debug `test` job;
//! `PLAYOUT_SEEDS=<n>` widens every cell to `n` seeds locally. Each cell
//! prints a reach table (acts and agendas reached, defeats, endings), which is
//! information and never asserted, so a change that reshuffles every game
//! can't fail CI by luck.
//!
//! A playout that breaks a promise is a bug: it gets an issue and an entry in
//! [`KNOWN_FAILURES`], which the cell skips. [`every_known_failure_still_fails`]
//! fails once a listed playout passes, so the list can't go stale.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Instant;

use cards::decks::{WeaknessChoice, DEFAULT_DECKS};
use cards::impls::{attic, emergency_cache, roland_banks};
use game_core::action::RosterEntry;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::Registries;
use game_core::rng::RngState;
use game_core::scenario::{ResolutionId, ScenarioEnding};
use game_core::state::{CardCode, GameState, InvestigatorId};
use game_core::test_support::{
    pick_distinct, play, seat_roster, Playout, PlayoutConfig, PlayoutStart, SetupInputs,
    TestSession,
};
use scenarios::the_gathering;

/// The production registries: the real corpus, whose weakness pool the
/// random basic weaknesses are drawn from, and the real scenario modules.
const REGISTRIES: Registries = Registries {
    cards: &cards::REGISTRY,
    scenarios: &scenarios::REGISTRY,
};

/// Where in The Gathering a playout starts. Only the opening for now; the
/// staged mid-scenario starts join as variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Start {
    /// The scenario as set up, the roster seated through `seat_and_open`.
    Opening,
}

impl fmt::Display for Start {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opening => write!(f, "the opening"),
        }
    }
}

/// A playout known to break a promise, skipped by its cell until its issue is
/// fixed.
struct KnownFailure {
    start: Start,
    seats: usize,
    seed: u64,
    /// The GitHub issue that tracks the bug.
    issue: u32,
}

/// Every playout known to fail, with the issue that tracks it.
const KNOWN_FAILURES: &[KnownFailure] = &[
    KnownFailure {
        start: Start::Opening,
        seats: 2,
        seed: 1,
        issue: 1592,
    },
    KnownFailure {
        start: Start::Opening,
        seats: 2,
        seed: 9,
        issue: 1592,
    },
];

/// How many seeds a cell plays in CI at `seats` seats, sized to about 10 s of
/// the debug `test` job each. A game's applies cost more the more seats there
/// are, and a 4-seat game runs longest, so the counts fall with the seats.
fn ci_seeds(seats: usize) -> u64 {
    match seats {
        1 => 10,
        2 => 4,
        _ => 1,
    }
}

/// The most answers one playout sends before it counts as a loop. The
/// Gathering's agendas take 3 + 7 + 10 doom and Mythos places one a round,
/// so a game ends within about twenty rounds: about 300 answers at 4 seats
/// on the seeds measured.
const STEP_CAP: usize = 2_000;

/// Mixed into the seed for the game's own `rng`, so the game's shuffles draw
/// a different stream from the seat choice.
const GAME_STREAM: u64 = 0x9E37_79B9_7F4A_7C15;

/// Mixed into the seed for the driver's answers.
const CHOICE_STREAM: u64 = 0xD1B5_4A32_D192_ED03;

/// The seeds a cell at `seats` seats plays: `PLAYOUT_SEEDS` of them when it
/// is set, [`ci_seeds`] otherwise.
fn seeds(seats: usize) -> std::ops::Range<u64> {
    let count = std::env::var("PLAYOUT_SEEDS").map_or(ci_seeds(seats), |n| {
        n.parse()
            .unwrap_or_else(|_| panic!("PLAYOUT_SEEDS={n:?} is not a seed count"))
    });
    0..count
}

/// The JSON round-trip of the server's stored format.
fn json_round_trip(state: &GameState) -> GameState {
    let json = serde_json::to_string(state).expect("a state serializes");
    serde_json::from_str(&json).expect("a serialized state deserializes")
}

/// The setup inputs `seed` chooses at `seats` seats: distinct default-deck
/// investigators, each asking for a random basic weakness, the first chosen
/// leading, and the game's `rng` seeded.
fn setup_inputs(start: Start, seats: usize, seed: u64) -> SetupInputs {
    match start {
        Start::Opening => {
            let roster = pick_distinct(seed, seats, DEFAULT_DECKS.len())
                .into_iter()
                .map(|i| DEFAULT_DECKS[i].roster_entry(WeaknessChoice::Random))
                .collect();
            let mut setup = the_gathering::setup();
            setup.rng = RngState::new(seed ^ GAME_STREAM);
            SetupInputs {
                setup,
                roster,
                lead: 0,
            }
        }
    }
}

/// Play The Gathering from `start` at `seats` seats under `seed`.
fn playout(start: Start, seats: usize, seed: u64) -> Playout {
    play(
        PlayoutStart::Setup(setup_inputs(start, seats, seed)),
        &PlayoutConfig {
            registries: REGISTRIES,
            choice_seed: seed ^ CHOICE_STREAM,
            step_cap: STEP_CAP,
            round_trip: json_round_trip,
        },
    )
}

fn known_failure(start: Start, seats: usize, seed: u64) -> Option<&'static KnownFailure> {
    KNOWN_FAILURES
        .iter()
        .find(|known| (known.start, known.seats, known.seed) == (start, seats, seed))
}

/// How far a cell's playouts got: counts by act and agenda reached, defeats
/// and endings.
#[derive(Default)]
struct ReachTable {
    acts: BTreeMap<usize, usize>,
    agendas: BTreeMap<usize, usize>,
    defeats: BTreeMap<usize, usize>,
    endings: BTreeMap<String, usize>,
}

impl ReachTable {
    fn add(&mut self, playout: &Playout) {
        let reach = playout.reach;
        *self.acts.entry(reach.act_index + 1).or_default() += 1;
        *self.agendas.entry(reach.agenda_index + 1).or_default() += 1;
        *self.defeats.entry(reach.defeated).or_default() += 1;
        let ending = match &playout.ending {
            Ok(ending) => format!("{ending:?}"),
            Err(failure) => format!("failed: {:?}", failure.invariant),
        };
        *self.endings.entry(ending).or_default() += 1;
    }
}

impl fmt::Display for ReachTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn row<K: fmt::Display>(
            f: &mut fmt::Formatter<'_>,
            name: &str,
            counts: &BTreeMap<K, usize>,
        ) -> fmt::Result {
            write!(f, "  {name:<9}")?;
            for (key, count) in counts {
                write!(f, " {key}: {count},")?;
            }
            writeln!(f)
        }
        row(f, "act", &self.acts)?;
        row(f, "agenda", &self.agendas)?;
        row(f, "defeated", &self.defeats)?;
        row(f, "ending", &self.endings)
    }
}

/// Play every seed of the cell (`start`, `seats`) but the known failures,
/// print the cell's reach table, and fail naming every playout that broke a
/// promise, with its log.
fn play_cell(start: Start, seats: usize) {
    let began = Instant::now();
    let mut table = ReachTable::default();
    let mut failures = Vec::new();
    let mut played = 0;
    for seed in seeds(seats) {
        if known_failure(start, seats, seed).is_some() {
            continue;
        }
        let playout = playout(start, seats, seed);
        played += 1;
        table.add(&playout);
        if playout.ending.is_err() {
            failures.push(format!(
                "The Gathering from {start}, {seats} seats, seed {seed}: {}",
                playout.report()
            ));
        }
    }
    println!(
        "The Gathering from {start}, {seats} seats: {played} playouts in {:.1?}\n{table}",
        began.elapsed()
    );
    assert!(
        failures.is_empty(),
        "{} of {played} playouts broke a promise:\n\n{}",
        failures.len(),
        failures.join("\n\n"),
    );
}

#[test]
fn the_gathering_plays_from_the_opening_solo() {
    play_cell(Start::Opening, 1);
}

#[test]
fn the_gathering_plays_from_the_opening_at_two_seats() {
    play_cell(Start::Opening, 2);
}

#[test]
fn the_gathering_plays_from_the_opening_at_four_seats() {
    play_cell(Start::Opening, 4);
}

/// A listed known failure that now passes has been fixed: its entry goes.
#[test]
fn every_known_failure_still_fails() {
    for known in KNOWN_FAILURES {
        let playout = playout(known.start, known.seats, known.seed);
        assert!(
            playout.ending.is_err(),
            "The Gathering from {}, {} seats, seed {} now plays clean: #{} looks \
             fixed, so remove its entry from KNOWN_FAILURES",
            known.start,
            known.seats,
            known.seed,
            known.issue,
        );
    }
}

/// Solo Roland after act 1 (Trapped 01108) advanced for real, which put the
/// Attic (01113, victory 1) into play: the Attic revealed with no clues on
/// it, as if investigated clean, and the terminal agenda one doom short, so
/// round 2's Mythos doom advances it and its reverse ends the game at
/// Resolution 3 (*"If the investigators are at Act 1 or 2"*), whatever
/// Roland does in round 1. Stand-in: a deck of Emergency Caches, which ask
/// nothing.
fn about_to_resolve_with_the_attic_cleared() -> GameState {
    const ROLAND: InvestigatorId = InvestigatorId(1);
    let roster = [RosterEntry {
        investigator: CardCode::new(roland_banks::CODE),
        deck: vec![CardCode::new(emergency_cache::CODE); 8],
        random_basic_weaknesses: 0,
    }];
    let mut seated = seat_roster(the_gathering::setup(), &roster, REGISTRIES, None)
        .finish()
        .state;
    seated
        .investigators
        .get_mut(&ROLAND)
        .expect("Roland seated")
        .clues = 2;
    let mut state = TestSession::new(seated, REGISTRIES)
        .take(&TurnAction::AdvanceAct {
            investigator: ROLAND,
        })
        .finish()
        .state;
    assert_eq!(state.act_index, 1, "act 1 advanced");
    let attic = state
        .locations
        .values_mut()
        .find(|location| location.code.as_str() == attic::CODE)
        .expect("act 1's reverse put the Attic into play");
    attic.revealed = true;
    attic.clues = 0;
    state.agenda_index = 2;
    state.agenda_doom = state.agenda_deck[2].doom_threshold - 1;
    state
}

/// The resolving apply goes unchecked. *"At the end of a scenario, place each
/// victory point location that is in play, revealed, and with no clues on it
/// in the victory display"* (`glossary/Victory_Display_Victory_Points.md`):
/// the engine copies the code there and leaves the location in play, so the
/// Attic is counted twice after it.
#[test]
fn the_apply_that_resolves_the_scenario_is_not_checked_for_conservation() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(about_to_resolve_with_the_attic_cleared()),
            &PlayoutConfig {
                registries: REGISTRIES,
                choice_seed: seed,
                step_cap: STEP_CAP,
                round_trip: json_round_trip,
            },
        );
        assert_eq!(
            playout.ending,
            Ok(ScenarioEnding::Resolution(ResolutionId::new(3))),
            "seed {seed}:\n{}",
            playout.report(),
        );
        let end = &playout.end_state;
        assert!(
            end.victory_display
                .iter()
                .any(|c| c.as_str() == attic::CODE)
                && end
                    .locations
                    .values()
                    .any(|l| l.code.as_str() == attic::CODE),
            "seed {seed}: the Attic is both in the victory display and in play"
        );
    }
}
