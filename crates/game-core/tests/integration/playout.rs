//! The playout driver's own tests. Each plays a small staged game whose every
//! run of uniform answers comes to the same observable ending, so the tests
//! hold whatever the driver's rng draws. They show the net can fail, as well
//! as pass.
//!
//! Synthetic probes only (ADR 0016): the `_po_*` codes model one primitive
//! each and stand in for no printed card. They live here, the one file that
//! reads them.

use std::sync::LazyLock;

use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, Registries};
use game_core::scenario::{ResolutionId, ScenarioEnding, ScenarioRegistry};
use game_core::state::{GameState, GameStateBuilder, InvestigatorId};
use game_core::test_support::{
    agenda, play, seat, terminal_code, Invariant, MockRegistry, PlayoutConfig, PlayoutStart,
};

const INV: InvestigatorId = InvestigatorId(1);

/// An agenda whose Forced ability, at the end of the Enemy phase, runs a
/// native that rejects whatever the board.
const REJECTING_AGENDA: &str = "_po_rejecting_agenda";

/// The native tag [`REJECTING_AGENDA`] runs.
const REJECTS: &str = "_po_rejects";

/// A card for the deck, so Upkeep's draw finds one.
const FILLER: &str = "_po_filler";

fn rejects(_cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    EngineOutcome::Rejected {
        reason: "the probe rejects".into(),
    }
}

fn forced_rejection() -> Vec<Ability> {
    vec![dsl::forced_on_event(
        EventPattern::PhaseEnded {
            phase: dsl::Phase::Enemy,
        },
        EventTiming::After,
        dsl::native(REJECTS),
    )]
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(REJECTING_AGENDA, forced_rejection)
            .with_native_effect(REJECTS, rejects)
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

/// The JSON round-trip the server's stored format makes.
fn json_round_trip(state: &GameState) -> GameState {
    let json = serde_json::to_string(state).expect("a state serializes");
    serde_json::from_str(&json).expect("a serialized state deserializes")
}

fn config(choice_seed: u64) -> PlayoutConfig {
    PlayoutConfig {
        registries: registries(),
        choice_seed,
        step_cap: 200,
        round_trip: json_round_trip,
    }
}

/// `INV`'s open turn in round 1, under the one agenda `agenda`.
fn under(agenda: game_core::test_support::StagedAgenda) -> GameState {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).deck([FILLER; 10]))
        .open_turn(INV)
        .with_agenda_deck([agenda])
        .build()
}

/// A terminal agenda that one doom advances: round 2's Mythos phase places
/// it, whatever the investigator did in round 1, and its reverse reaches
/// resolution 2.
fn doomed_to_resolution_two() -> GameState {
    under(agenda(terminal_code(2), 1))
}

#[test]
fn a_game_that_reaches_a_resolution_is_reported_resolved() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(doomed_to_resolution_two()),
            &config(seed),
        );
        assert_eq!(
            playout.ending,
            Ok(ScenarioEnding::Resolution(ResolutionId::new(2))),
            "seed {seed}:\n{}",
            playout.report(),
        );
        assert_eq!(
            playout.reach.ending,
            Some(ScenarioEnding::Resolution(ResolutionId::new(2)))
        );
    }
}

#[test]
fn a_conforming_answer_the_engine_rejects_is_an_accepted_failure_at_its_step() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(under(agenda(REJECTING_AGENDA, 10))),
            &config(seed),
        );
        let failure = playout
            .ending
            .clone()
            .expect_err("ending the Enemy phase is rejected");
        assert_eq!(failure.invariant, Invariant::Accepted, "{failure}");
        assert_eq!(
            failure.step,
            playout.log.len() + 1,
            "the failed answer is the step after the last one logged",
        );
        assert!(
            failure.action.is_some(),
            "the failure names the answer the engine rejected"
        );
        assert!(failure.request.is_some(), "and the prompt it answered");
    }
}

#[test]
fn a_log_replayed_against_a_different_start_is_a_replay_failure() {
    let mut playout = play(PlayoutStart::Seated(doomed_to_resolution_two()), &config(0));
    assert!(playout.ending.is_ok(), "{}", playout.report());
    playout
        .start
        .investigators
        .get_mut(&INV)
        .expect("seated")
        .resources += 7;

    let failure = playout
        .check_replay(registries(), 0, json_round_trip)
        .expect_err("the replay ends somewhere else");
    assert_eq!(failure.invariant, Invariant::Replay, "{failure}");
}

#[test]
fn a_playout_past_its_step_cap_fails() {
    let playout = play(
        PlayoutStart::Seated(doomed_to_resolution_two()),
        &PlayoutConfig {
            step_cap: 0,
            ..config(0)
        },
    );
    let failure = playout.ending.expect_err("no step was allowed");
    assert_eq!(failure.invariant, Invariant::StepCap, "{failure}");
}
