//! The Gathering played by the playout driver: seeded uniform answers from the
//! opening and from two staged starts, act 2 and act 3, with the engine's
//! standing promises checked after every apply and once per game (see
//! `game_core::test_support::play`). Two runs play it: the playout net, fixed
//! seeds at 1, 2 and 4 seats in every `cargo test`, and the playout sweep,
//! random seeds at 1 to 4 seats run daily (below).
//!
//! Random play from the opening almost never gets past act 2, so the late
//! acts get their coverage from the staged starts. Each is reached through
//! real engine actions from the same seated table (see [`stage`]), and the
//! driver plays, replays and round-trips from the staged state.
//!
//! Each seed chooses who sits down (distinct investigators with their
//! hand-built decks, each with a random basic weakness), the game's own `rng` seed, and the driver's
//! answers, from separate streams. The registries are the production
//! pair, as the server's, because `scenarios::TEST_REGISTRIES` has no weakness
//! pool to draw a random basic weakness from.
//!
//! The net has one `#[test]` per (start, seat count) cell, so the cells run in
//! parallel.
//! Each cell's seed count ([`ci_seeds`]) fits at most 5 s of a local debug run
//! on one thread, and is held to under about 8 s on the slowest runner CI's
//! debug `test` job has been timed on, inside a budget of about 10 s; a 4-seat
//! cell plays at least 3 seeds.
//! CI's runners vary about twofold in speed, so a cell takes 3–5 s on most.
//! `PLAYOUT_SEEDS=<n>` widens every cell to at least `n` seeds locally, never
//! fewer than CI plays. Each cell prints a reach table (acts and agendas
//! reached, defeats, endings), which is information and never asserted, so a
//! change that reshuffles every game can't fail CI by luck.
//!
//! A playout that breaks a promise is a bug: it gets an issue and an entry in
//! [`KNOWN_FAILURES`], naming the promise it breaks, which the cell skips.
//! [`every_known_failure_still_fails`] fails once a listed playout passes or
//! breaks a different promise, so the list can't go stale.
//!
//! # The playout sweep
//!
//! The cells above are the playout net: fixed seeds, sized for every PR, a
//! regression check. The sweep searches instead. Its cells, one `#[ignore]`d
//! `sweep_*` test per start, play random seeds in a release build for a time
//! budget, and `.github/workflows/playout-sweep.yml` runs each daily on its
//! own runner, listing the cells by that name prefix. Each seed also draws its
//! seat count, 1 to 4, so every cell plays every table size. A cell plays on
//! past a failure, and at the end fails naming every broken promise, with a
//! few example seeds each. Nothing it finds goes into [`KNOWN_FAILURES`]: a
//! seed replays its game only at the commit it ran on.
//!
//! Run it locally with
//! `cargo test --profile sweep -p scenarios --test integration -- --ignored sweep_ --nocapture`,
//! shaped by these variables:
//!
//! - `PLAYOUT_SWEEP_SECS`: each cell's budget in seconds (default 60).
//! - `PLAYOUT_SWEEP_BASE`: the base seed, which each cell draws for itself
//!   (default random, always printed).
//! - `PLAYOUT_SWEEP_REPLAY=<seed>`: play just that seed and print its log.
//! - `PLAYOUT_SWEEP_SUMMARY=<path>`: append a markdown summary there.
//! - `PLAYOUT_SWEEP_COMMIT=<sha>`: the commit the summary names, to replay a
//!   seed at.

use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs::OpenOptions;
use std::hash::{BuildHasher as _, RandomState};
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::time::{Duration, Instant, SystemTime};

use card_dsl::card_data::CardCode;
use cards::codes::{GHOUL_PRIEST, HALLWAY, STUDY};
use cards::impls::{attic, cellar, emergency_cache, parlor, roland_banks};
use cards::weakness_pool;
use game_core::action::{Action, InputResponse, PlayerAction, RosterEntry};
use game_core::creation::CreationInputs;
use game_core::engine::enumerate::{self, TurnAction};
use game_core::engine::{self, EngineOutcome, InputKind, InputRequest, OptionTarget, Registries};
use game_core::scenario::{ResolutionId, ScenarioEnding};
use game_core::state::{GameState, InvestigatorId, InvestigatorRecord};
use game_core::test_support::{
    index_source, pick_distinct, play, start_keeping_hands, Invariant, Playout, PlayoutConfig,
    PlayoutStart, TestSession,
};
use scenarios::night_of_the_zealot;

use crate::common;
use crate::hand_built_decks::{HandBuiltDeck, HAND_BUILT_DECKS};

/// The production registries: the real corpus, whose weakness pool the
/// random basic weaknesses are drawn from, and the real scenario modules.
const REGISTRIES: Registries = Registries {
    cards: &cards::REGISTRY,
    scenarios: &scenarios::REGISTRY,
};

/// Where in The Gathering a playout starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Start {
    /// The start of the game, from its creation inputs.
    Opening,
    /// Act 2, The Barrier (01109), current: clues seeded, then act 1,
    /// Trapped (01108), advanced for real, since the rooms enter play only
    /// through its reverse. Staged by [`stage`].
    Act2,
    /// Act 3, What Have You Done? (01110), current: act 2's round-end clue
    /// spend taken for real, its reverse having spawned the Ghoul Priest.
    /// Staged by [`stage`].
    Act3,
}

impl fmt::Display for Start {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opening => write!(f, "the opening"),
            Self::Act2 => write!(f, "act 2"),
            Self::Act3 => write!(f, "act 3"),
        }
    }
}

/// A playout known to break a promise, skipped by its cell until its issue is
/// fixed.
struct KnownFailure {
    start: Start,
    seats: usize,
    seed: u64,
    /// The promise it breaks.
    invariant: Invariant,
    /// The GitHub issue that tracks the bug.
    issue: u32,
}

/// Every playout known to fail, with the issue that tracks it.
const KNOWN_FAILURES: &[KnownFailure] = &[];

/// How many seeds the cell (`start`, `seats`) plays in CI, sized as the
/// module docs describe. A game's applies cost more the more seats there
/// are, and a 4-seat game runs longest, so the counts fall with the seats.
/// A game from act 3 is short, since the Ghoul Priest is already hunting, so
/// its counts run higher.
fn ci_seeds(start: Start, seats: usize) -> u64 {
    // Seeds at 1, 2 and 4 seats.
    let [solo, two, four] = match start {
        Start::Opening => [30, 12, 4],
        Start::Act2 => [20, 11, 4],
        Start::Act3 => [80, 30, 9],
    };
    match seats {
        1 => solo,
        2 => two,
        _ => four,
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

/// Mixed into the seed for the random basic weaknesses.
const WEAKNESS_STREAM: u64 = 0xA076_1D64_78BD_642F;

/// Mixed into the seed for the driver's answers.
const CHOICE_STREAM: u64 = 0xD1B5_4A32_D192_ED03;

/// The seeds the cell (`start`, `seats`) plays: [`ci_seeds`] of them, or
/// `PLAYOUT_SEEDS` when it is set and more.
fn seeds(start: Start, seats: usize) -> std::ops::Range<u64> {
    let ci = ci_seeds(start, seats);
    let count = env_u64("PLAYOUT_SEEDS").map_or(ci, |n| n.max(ci));
    0..count
}

/// The JSON round-trip of the server's stored format.
fn json_round_trip(state: &GameState) -> GameState {
    let json = serde_json::to_string(state).expect("a state serializes");
    serde_json::from_str(&json).expect("a serialized state deserializes")
}

/// The creation inputs `seed` chooses at `seats` seats: distinct investigators
/// with their hand-built decks, each dealt a random basic weakness as Begin campaign deals
/// it, the first chosen leading, and the game's `rng` seeded.
fn creation_inputs(seats: usize, seed: u64) -> CreationInputs {
    let picked: Vec<&HandBuiltDeck> = pick_distinct(seed, seats, HAND_BUILT_DECKS.len())
        .into_iter()
        .map(|i| &HAND_BUILT_DECKS[i])
        .collect();
    let pool = REGISTRIES.cards.weakness_pool();
    let dealt = weakness_pool::deal_basic_weaknesses(
        pool,
        picked.len(),
        index_source(seed ^ WEAKNESS_STREAM),
    )
    .expect("the pool holds a weakness for every seat");
    let record = picked.iter().zip(dealt).fold(
        night_of_the_zealot::CAMPAIGN.new_standard_record(),
        |record, (deck, weakness)| {
            record.with_investigator(
                deck.investigator.clone(),
                InvestigatorRecord {
                    basic_weaknesses: vec![weakness],
                    ..InvestigatorRecord::default()
                },
            )
        },
    );
    let roster = picked
        .iter()
        .map(|deck| deck.seated(&record.investigators()[&deck.investigator]))
        .collect();
    CreationInputs {
        seed: seed ^ GAME_STREAM,
        remaining_weakness_pool: weakness_pool::remaining_pool(pool, &record),
        campaign_record: record,
        ..common::gathering_inputs(roster)
    }
}

/// Where the playout of `start` at `seats` seats under `seed` begins: the
/// creation inputs for the opening, the staged state otherwise. A staged start
/// is replayed and round-tripped from the staged state.
fn playout_start(start: Start, seats: usize, seed: u64) -> PlayoutStart {
    match start {
        Start::Opening => PlayoutStart::Inputs(creation_inputs(seats, seed)),
        Start::Act2 | Start::Act3 => PlayoutStart::Seated(Box::new(stage(start, seats, seed))),
    }
}

/// The Gathering started as [`creation_inputs`] chooses, then played by real
/// engine actions to `start`, which is staged: [`Start::Act2`] or
/// [`Start::Act3`]. The state rests at the first prompt after the last act
/// advance the start needs, and the driver takes over from there.
///
/// Clues are seeded rather than investigated for: exactly each act's
/// requisite, so no surplus asks who spends what. Trapped asks 2 per
/// investigator and is advanced from the first turn menu; The Barrier asks 3
/// per investigator, seeded once act 1 has advanced, and is advanced from its
/// round-end window (*"When the round ends, investigators in the hallway may,
/// as a group, spend the requisite number of clues to advance."*), so every
/// seat ends its turn first. Its reverse spawns the Ghoul Priest; the Mythos
/// draw that follows is left to the driver. Every other prompt met on the way
/// gets [`passive_response`].
///
/// # Panics
///
/// If the engine rejects a staging answer or ends the game before the start
/// is reached: the start is then unreachable this way, a finding of its own.
fn stage(start: Start, seats: usize, seed: u64) -> GameState {
    let target_act = match start {
        Start::Opening => unreachable!("stage: the opening is not staged"),
        Start::Act2 => 1,
        Start::Act3 => 2,
    };
    let context = format!("staging {start} at {seats} seats, seed {seed}");
    // Not `start_keeping_hands`: the clues must be on the table before the
    // mulligans close, or the first turn menu is built without Trapped's
    // advance.
    let mut result = engine::start_game(&creation_inputs(seats, seed), REGISTRIES)
        .unwrap_or_else(|refusal| panic!("{context}: {refusal}"));
    seed_clues(&mut result.state, TRAPPED_CLUES_PER_INVESTIGATOR);
    let mut barrier_clues_seeded = false;
    loop {
        let request = match &result.outcome {
            EngineOutcome::AwaitingInput { request } => request.clone(),
            other => panic!("{context}: the engine rests at {other:?}"),
        };
        if result.state.act_index >= target_act {
            return result.state;
        }
        if result.state.act_index == 1 && !barrier_clues_seeded {
            seed_clues(&mut result.state, BARRIER_CLUES_PER_INVESTIGATOR);
            barrier_clues_seeded = true;
        }
        let response = staging_response(&result.state, &request);
        let investigator = request
            .answerer(&response)
            .unwrap_or_else(|| panic!("{context}: {:?} names no answerer", request.prompt));
        result = engine::apply(
            result.state,
            Action::Player(PlayerAction::ResolveInput {
                investigator,
                response,
            }),
            REGISTRIES,
        );
    }
}

/// Trapped (01108) prints 2 clues per investigator.
const TRAPPED_CLUES_PER_INVESTIGATOR: u8 = 2;

/// The Barrier (01109) prints 3 clues per investigator.
const BARRIER_CLUES_PER_INVESTIGATOR: u8 = 3;

/// Give every investigator exactly `clues` clues.
fn seed_clues(state: &mut GameState, clues: u8) {
    for investigator in state.investigators.values_mut() {
        investigator.clues = clues;
    }
}

/// How the stager answers `request`: at the turn menu, advance act 1 while
/// it is current, else end the turn; at a prompt offering the act, The
/// Barrier's round-end spend, take it; anything else, the
/// [`passive_response`].
fn staging_response(state: &GameState, request: &InputRequest) -> InputResponse {
    if matches!(request.target, Some(OptionTarget::TurnControl(_))) {
        let menu = enumerate::legal_actions(state, REGISTRIES.cards);
        let wanted = |action: &TurnAction| match action {
            TurnAction::AdvanceAct { .. } => state.act_index == 0,
            TurnAction::EndTurn => state.act_index > 0,
            _ => false,
        };
        let index = menu
            .iter()
            .position(wanted)
            .unwrap_or_else(|| panic!("staging: the turn menu offers neither move: {menu:?}"));
        return InputResponse::PickSingle(request.options[index].id);
    }
    if state.act_index == 1 {
        if let Some(option) = request
            .options
            .iter()
            .find(|option| option.target == Some(OptionTarget::Act))
        {
            return InputResponse::PickSingle(option.id);
        }
    }
    passive_response(request)
}

/// The fixed passive answer to a prompt met while staging: Skip where it
/// may be skipped, else the first option (the fewest a pick of several may
/// take, from the front).
fn passive_response(request: &InputRequest) -> InputResponse {
    if request.skippable {
        return InputResponse::Skip;
    }
    match request.kind {
        InputKind::Confirm => InputResponse::Confirm,
        InputKind::PickSingle => InputResponse::PickSingle(request.options[0].id),
        InputKind::PickMultiple(count) => InputResponse::PickMultiple {
            selected: request.options[..count.min as usize]
                .iter()
                .map(|option| option.id)
                .collect(),
        },
        InputKind::Assign(_) => panic!(
            "staging: no passive answer to the assignment {:?}",
            request.prompt
        ),
    }
}

/// How a Gathering playout is run, its answers drawn from `choice_seed`.
fn config(choice_seed: u64) -> PlayoutConfig {
    PlayoutConfig {
        registries: REGISTRIES,
        choice_seed,
        step_cap: STEP_CAP,
        round_trip: json_round_trip,
    }
}

/// Play The Gathering from `start` at `seats` seats under `seed`.
fn playout(start: Start, seats: usize, seed: u64) -> Playout {
    play(
        playout_start(start, seats, seed),
        &config(seed ^ CHOICE_STREAM),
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
    for seed in seeds(start, seats) {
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

/// Whether the location printed as `code` is in play.
fn location_in_play(state: &GameState, code: &CardCode) -> bool {
    state
        .locations
        .values()
        .any(|location| location.code == *code)
}

/// Trapped's reverse: *"Put into play the set-aside Hallway, Cellar, Attic,
/// and Parlor. ... Remove the Study from the game."*
fn assert_rooms_in_play(state: &GameState, context: &str) {
    for room in [HALLWAY, attic::CODE, cellar::CODE, parlor::CODE] {
        assert!(location_in_play(state, &room), "{context}: {room} in play");
    }
    assert!(
        !location_in_play(state, &STUDY),
        "{context}: the Study removed from the game"
    );
}

#[test]
fn act_2_is_staged_through_trapped_at_every_seat_count() {
    for seats in [1, 2, 4] {
        for seed in 0..3 {
            let context = format!("{seats} seats, seed {seed}");
            let state = stage(Start::Act2, seats, seed);
            assert_eq!(state.act_index, 1, "{context}: The Barrier current");
            assert_rooms_in_play(&state, &context);
            assert!(state.ending.is_none(), "{context}: still playing");
        }
    }
}

#[test]
fn act_3_is_staged_through_the_barrier_at_every_seat_count() {
    for seats in [1, 2, 4] {
        for seed in 0..3 {
            let context = format!("{seats} seats, seed {seed}");
            let state = stage(Start::Act3, seats, seed);
            assert_eq!(state.act_index, 2, "{context}: What Have You Done? current");
            assert_rooms_in_play(&state, &context);
            assert!(
                state
                    .enemies
                    .values()
                    .any(|enemy| enemy.code == GHOUL_PRIEST),
                "{context}: The Barrier's reverse spawned the Ghoul Priest"
            );
            assert!(state.ending.is_none(), "{context}: still playing");
        }
    }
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

#[test]
fn the_gathering_plays_from_act_2_solo() {
    play_cell(Start::Act2, 1);
}

#[test]
fn the_gathering_plays_from_act_2_at_two_seats() {
    play_cell(Start::Act2, 2);
}

#[test]
fn the_gathering_plays_from_act_2_at_four_seats() {
    play_cell(Start::Act2, 4);
}

#[test]
fn the_gathering_plays_from_act_3_solo() {
    play_cell(Start::Act3, 1);
}

#[test]
fn the_gathering_plays_from_act_3_at_two_seats() {
    play_cell(Start::Act3, 2);
}

#[test]
fn the_gathering_plays_from_act_3_at_four_seats() {
    play_cell(Start::Act3, 4);
}

/// A listed known failure that now passes has been fixed: its entry goes.
/// One that breaks a different promise has changed: its entry is re-triaged.
#[test]
fn every_known_failure_still_fails() {
    for known in KNOWN_FAILURES {
        let playout = playout(known.start, known.seats, known.seed);
        let named = format!(
            "The Gathering from {}, {} seats, seed {}",
            known.start, known.seats, known.seed
        );
        match &playout.ending {
            Ok(_) => panic!(
                "{named} now plays clean: #{} looks fixed, so remove its entry from \
                 KNOWN_FAILURES",
                known.issue,
            ),
            Err(failure) => assert_eq!(
                failure.invariant,
                known.invariant,
                "{named} now breaks a different promise than #{} lists: re-triage its \
                 KNOWN_FAILURES entry\n{}",
                known.issue,
                playout.report(),
            ),
        }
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
    let roster = vec![RosterEntry {
        investigator: roland_banks::CODE,
        deck: vec![emergency_cache::CODE; 8],
    }];
    let mut seated = start_keeping_hands(&common::gathering_inputs(roster), REGISTRIES)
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
        .find(|location| location.code == attic::CODE)
        .expect("act 1's reverse put the Attic into play");
    attic.revealed = true;
    attic.clues = 0;
    state.agenda_index = 2;
    state.agenda_deck[2].in_play.doom = state.agenda_deck[2].doom_threshold - 1;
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
            PlayoutStart::Seated(Box::new(about_to_resolve_with_the_attic_cleared())),
            &config(seed),
        );
        assert_eq!(
            playout.ending,
            Ok(ScenarioEnding::Resolution(ResolutionId::new(3))),
            "seed {seed}:\n{}",
            playout.report(),
        );
        let end = &playout.end_state;
        assert!(
            end.victory_display.contains(&attic::CODE) && location_in_play(end, &attic::CODE),
            "seed {seed}: the Attic is both in the victory display and in play"
        );
    }
}

/// The most seats a sweep seed draws.
const SWEEP_MAX_SEATS: usize = 4;

/// Mixed into a sweep seed for its seat count, so the count draws a different
/// stream from the seat choice.
const SEATS_STREAM: u64 = 0x2545_F491_4F6C_DD1D;

/// How many seeds the sweep's summary names for each broken promise.
const SWEEP_EXAMPLES: usize = 5;

/// The seat count a sweep seed draws, uniformly from 1 to [`SWEEP_MAX_SEATS`]:
/// one index drawn from `0..SWEEP_MAX_SEATS`, plus one.
fn sweep_seats(seed: u64) -> usize {
    pick_distinct(seed ^ SEATS_STREAM, 1, SWEEP_MAX_SEATS)[0] + 1
}

/// "1 seat", "2 seats", and so on.
fn seats_label(seats: usize) -> String {
    let plural = if seats == 1 { "" } else { "s" };
    format!("{seats} seat{plural}")
}

/// The number the environment variable `name` holds, if it is set.
fn env_u64(name: &str) -> Option<u64> {
    let value = env::var(name).ok()?;
    Some(
        value
            .parse()
            .unwrap_or_else(|_| panic!("{name}={value:?} is not a number")),
    )
}

/// A base seed no earlier run is likely to have used.
fn random_base() -> u64 {
    RandomState::new().hash_one(SystemTime::now())
}

/// What a sweep playout broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// One of the promises the driver checks.
    Promise(Invariant),
    /// A panic outside the applies the driver guards: while staging the
    /// start, or in the driver's own checks.
    Panic,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Promise(invariant) => write!(f, "{invariant:?}"),
            Self::Panic => write!(f, "a panic outside a guarded apply"),
        }
    }
}

/// A sweep playout that broke something.
struct Finding {
    seed: u64,
    seats: usize,
    /// The log that shows it: the playout's report, or the panic's message.
    report: String,
}

/// Play the sweep seed `seed` from `start`, adding it to its seat count's
/// reach table. A panic the driver doesn't catch is caught here, so it costs
/// the cell one seed rather than every finding so far.
fn sweep_one(
    start: Start,
    seed: u64,
    tables: &mut BTreeMap<usize, ReachTable>,
) -> Option<(Broken, Finding)> {
    let seats = sweep_seats(seed);
    let finding = |broken: Broken, report: String| {
        Some((
            broken,
            Finding {
                seed,
                seats,
                report,
            },
        ))
    };
    match panic::catch_unwind(AssertUnwindSafe(|| playout(start, seats, seed))) {
        Ok(playout) => {
            tables.entry(seats).or_default().add(&playout);
            match &playout.ending {
                Ok(_) => None,
                Err(failure) => finding(Broken::Promise(failure.invariant), playout.report()),
            }
        }
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_else(|| "a panic with no message".to_owned());
            finding(Broken::Panic, message)
        }
    }
}

/// What a sweep cell ran and found.
struct Sweep {
    start: Start,
    /// The test's path in the binary, for the command that replays a seed.
    test: String,
    base: u64,
    played: u64,
    elapsed: Duration,
    tables: BTreeMap<usize, ReachTable>,
    /// Every failing seed, by what it broke, in the order first met.
    findings: Vec<(Broken, Vec<Finding>)>,
}

impl Sweep {
    /// Record `finding` under what it broke.
    fn add(&mut self, broken: Broken, finding: Finding) {
        match self.findings.iter_mut().find(|(seen, _)| *seen == broken) {
            Some((_, findings)) => findings.push(finding),
            None => self.findings.push((broken, vec![finding])),
        }
    }
}

impl fmt::Display for Sweep {
    /// The cell's summary in markdown: what ran, the reach tables by seat
    /// count, and each broken promise with example seeds and how to replay
    /// one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let commit = env::var("PLAYOUT_SWEEP_COMMIT").ok();
        writeln!(f, "## Playout sweep: The Gathering from {}\n", self.start)?;
        writeln!(
            f,
            "{} playouts in {:.0?} from base seed `{}`, at commit `{}`.\n",
            self.played,
            self.elapsed,
            self.base,
            commit.as_deref().unwrap_or("(the working tree)"),
        )?;
        writeln!(f, "```text")?;
        for (seats, table) in &self.tables {
            writeln!(f, "{}:\n{table}", seats_label(*seats))?;
        }
        writeln!(f, "```\n")?;
        if self.findings.is_empty() {
            return writeln!(f, "No promise broken.");
        }
        writeln!(f, "### Broken promises\n")?;
        for (broken, findings) in &self.findings {
            let examples: Vec<String> = findings
                .iter()
                .take(SWEEP_EXAMPLES)
                .map(|finding| format!("`{}` ({})", finding.seed, seats_label(finding.seats)))
                .collect();
            writeln!(
                f,
                "- **{broken}**: {} playouts, e.g. {}",
                findings.len(),
                examples.join(", ")
            )?;
        }
        writeln!(f, "\nReplay a seed:\n\n```sh")?;
        if let Some(commit) = &commit {
            writeln!(f, "git checkout {commit}")?;
        }
        writeln!(
            f,
            "PLAYOUT_SWEEP_REPLAY=<seed> cargo test --profile sweep -p scenarios --test integration \
             -- --ignored --exact {} --nocapture\n```",
            self.test,
        )
    }
}

/// Replay the sweep seed `seed` from `start`: print its log, and fail if it
/// broke a promise.
fn replay_sweep_seed(start: Start, seed: u64) {
    let seats = sweep_seats(seed);
    let playout = playout(start, seats, seed);
    println!(
        "The Gathering from {start}, {}, seed {seed}:\n{}",
        seats_label(seats),
        playout.report()
    );
    assert!(playout.ending.is_ok(), "seed {seed} broke a promise");
}

/// Sweep The Gathering from `start` as the module docs describe; `cell` is
/// the calling test's name.
fn sweep_cell(start: Start, cell: &str) {
    if let Some(seed) = env_u64("PLAYOUT_SWEEP_REPLAY") {
        replay_sweep_seed(start, seed);
        return;
    }
    let budget = Duration::from_secs(env_u64("PLAYOUT_SWEEP_SECS").unwrap_or(60));
    let base = env_u64("PLAYOUT_SWEEP_BASE").unwrap_or_else(random_base);
    println!("Sweeping The Gathering from {start} for {budget:?} from base seed {base}");
    let module = module_path!()
        .split_once("::")
        .map_or(module_path!(), |(_, module)| module);
    let mut sweep = Sweep {
        start,
        test: format!("{module}::{cell}"),
        base,
        played: 0,
        elapsed: Duration::ZERO,
        tables: BTreeMap::new(),
        findings: Vec::new(),
    };
    let began = Instant::now();
    while began.elapsed() < budget {
        let seed = base.wrapping_add(sweep.played);
        sweep.played += 1;
        if let Some((broken, finding)) = sweep_one(start, seed, &mut sweep.tables) {
            println!("{broken}: seed {seed} at {}", seats_label(finding.seats));
            sweep.add(broken, finding);
        }
    }
    sweep.elapsed = began.elapsed();
    let summary = sweep.to_string();
    println!("{summary}");
    if let Ok(path) = env::var("PLAYOUT_SWEEP_SUMMARY") {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| writeln!(file, "{summary}"))
            .unwrap_or_else(|error| panic!("writing the summary to {path}: {error}"));
    }
    let first_logs: Vec<String> = sweep
        .findings
        .iter()
        .map(|(broken, findings)| {
            let first = &findings[0];
            format!(
                "{broken}, seed {} at {}:\n{}",
                first.seed,
                seats_label(first.seats),
                first.report
            )
        })
        .collect();
    assert!(
        sweep.findings.is_empty(),
        "the sweep broke {} promise(s); the first playout of each:\n\n{}",
        sweep.findings.len(),
        first_logs.join("\n\n"),
    );
}

#[test]
#[ignore = "the playout sweep: run by .github/workflows/playout-sweep.yml"]
fn sweep_from_the_opening() {
    sweep_cell(Start::Opening, "sweep_from_the_opening");
}

#[test]
#[ignore = "the playout sweep: run by .github/workflows/playout-sweep.yml"]
fn sweep_from_act_2() {
    sweep_cell(Start::Act2, "sweep_from_act_2");
}

#[test]
#[ignore = "the playout sweep: run by .github/workflows/playout-sweep.yml"]
fn sweep_from_act_3() {
    sweep_cell(Start::Act3, "sweep_from_act_3");
}
