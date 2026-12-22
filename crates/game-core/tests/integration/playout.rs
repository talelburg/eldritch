//! The playout driver's own tests. Each plays a small staged game whose every
//! run of uniform answers comes to the same observable ending, so the tests
//! hold whatever the driver's rng draws. They show the net can fail, as well
//! as pass.
//!
//! Synthetic probes only (ADR 0016): the `_po_*` codes model one primitive
//! each and stand in for no printed card. They live here, the one file that
//! reads them.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, Class, ClueValue, SkillIcons, Slot};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx, Registries};
use game_core::scenario::{
    ResolutionId, ScenarioEnding, ScenarioId, ScenarioModule, ScenarioRegistry,
};
use game_core::state::{GameState, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{
    agenda, location, play, seat, stock_inputs, terminal_code, test_card_metadata, Invariant,
    MockRegistry, PlayoutConfig, PlayoutStart, Seat, StagedAgenda, TEST_REGISTRIES,
};

const INV: InvestigatorId = InvestigatorId(1);

const HERE: LocationId = LocationId(10);

/// An agenda whose Forced ability, at the end of the Enemy phase, runs a
/// native that rejects whatever the board.
const REJECTING_AGENDA: &str = "_po_rejecting_agenda";

/// The native tag [`REJECTING_AGENDA`] runs.
const REJECTS: &str = "_po_rejects";

/// A card for the deck, so Upkeep's draw finds one.
const FILLER: &str = "_po_filler";

/// An agenda whose Forced ability, at the end of the Enemy phase, runs a
/// native that takes the encounter deck's top card and puts it nowhere.
const VANISHING_AGENDA: &str = "_po_vanishing_agenda";

/// The native tag [`VANISHING_AGENDA`] runs.
const VANISHES: &str = "_po_vanishes";

/// The encounter card [`VANISHES`] loses.
const LOST: &str = "_po_lost";

/// An ally with 2 health, so a deal of damage asks where its point goes.
const SOAKER: &str = "_po_soaker";

/// A location worth a victory point.
const VICTORY_LOCATION: &str = "_po_victory_location";

/// The scenario whose resolution deals its investigator 1 damage.
const PAUSES: &str = "_po_pauses";

static PAUSES_MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: |_| EngineOutcome::Done,
    resolution: |_, cx| cx.deal_harm(INV, 1, 0),
    layout: &[],
    map_cells: &[],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == PAUSES).then_some(&PAUSES_MODULE)
}

fn soaker() -> CardMetadata {
    let kind = CardKind::Asset {
        class: Class::Neutral,
        cost: Some(0),
        xp: None,
        slots: vec![Slot::Ally],
        health: Some(2),
        sanity: None,
        skill_icons: SkillIcons::default(),
        is_fast: false,
        deck_limit: 1,
        uses: None,
        play_only_during_turn: false,
    };
    test_card_metadata(SOAKER, "Probe Soaker", kind)
}

fn victory_location() -> CardMetadata {
    let kind = CardKind::Location {
        shroud: 2,
        printed_clues: ClueValue::Fixed(0),
        victory: Some(1),
    };
    test_card_metadata(VICTORY_LOCATION, "Probe Location", kind)
}

fn rejects(_cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    EngineOutcome::Rejected {
        reason: "the probe rejects".into(),
    }
}

/// Take the encounter deck's top card, then drop it: a card leaves every
/// zone.
fn vanishes(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    let _lost = cx.take_encounter_top();
    EngineOutcome::Done
}

/// A Forced ability running the native `tag` at the end of the Enemy phase.
fn forced_after_the_enemy_phase(tag: &str) -> Vec<Ability> {
    vec![dsl::forced_on_event(
        EventPattern::PhaseEnded {
            phase: dsl::Phase::Enemy,
        },
        EventTiming::After,
        dsl::native(tag),
    )]
}

fn forced_rejection() -> Vec<Ability> {
    forced_after_the_enemy_phase(REJECTS)
}

fn forced_vanishing() -> Vec<Ability> {
    forced_after_the_enemy_phase(VANISHES)
}

fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_abilities(REJECTING_AGENDA, forced_rejection)
            .with_native_effect(REJECTS, rejects)
            .with_abilities(VANISHING_AGENDA, forced_vanishing)
            .with_native_effect(VANISHES, vanishes)
            .with_card(soaker())
            .with_card(victory_location())
            .build(),
        scenarios: &ScenarioRegistry { module_for },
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
fn open_turn_under(agenda: StagedAgenda) -> GameState {
    open_turn_of(seat(1), agenda).build()
}

/// [`open_turn_under`] for the investigator `seat`, still to build.
fn open_turn_of(seat: Seat, agenda: StagedAgenda) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat.deck([FILLER; 10]))
        .open_turn(INV)
        .with_agenda_deck([agenda])
        .with_encounter_deck([LOST])
}

/// A terminal agenda that one doom advances: round 2's Mythos phase places
/// it, whatever the investigator did in round 1, and its reverse reaches
/// resolution 2.
fn doomed_to_resolution_two() -> GameState {
    open_turn_under(agenda(terminal_code(2), 1))
}

#[test]
fn a_game_that_reaches_a_resolution_is_reported_resolved() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(Box::new(doomed_to_resolution_two())),
            &config(seed),
        );
        assert_eq!(
            playout.ending,
            Ok(ScenarioEnding::Resolution(ResolutionId::new(2))),
            "seed {seed}:\n{}",
            playout.report(),
        );
    }
}

/// The ending is announced, and the victory location copied into the victory
/// display, by the apply before the last one.
#[test]
fn a_game_whose_resolution_pauses_is_reported_resolved() {
    let state = open_turn_of(seat(1).in_play([SOAKER]), agenda(terminal_code(2), 1))
        .with_location(location(HERE).as_card(VICTORY_LOCATION))
        .with_scenario_id(ScenarioId::new(PAUSES))
        .build();

    let playout = play(PlayoutStart::Seated(Box::new(state)), &config(0));

    assert_eq!(
        playout.ending,
        Ok(ScenarioEnding::Resolution(ResolutionId::new(2))),
        "{}",
        playout.report(),
    );
    assert_eq!(
        playout.asked.last().map(String::as_str),
        Some("Assign 1 damage"),
    );
    assert_eq!(playout.end_state.victory_display, [VICTORY_LOCATION.into()]);
}

#[test]
fn inputs_the_engine_refuses_are_a_started_failure_before_any_answer() {
    let playout = play(
        PlayoutStart::Inputs(stock_inputs(vec![])),
        &PlayoutConfig {
            registries: TEST_REGISTRIES,
            ..config(0)
        },
    );
    let failure = playout.ending.expect_err("an empty roster can't start");
    assert_eq!(failure.invariant, Invariant::Started, "{failure}");
    assert_eq!(failure.step, 0);
}

#[test]
fn a_conforming_answer_the_engine_rejects_is_an_accepted_failure_at_its_step() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(Box::new(open_turn_under(agenda(REJECTING_AGENDA, 10)))),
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
    let mut playout = play(
        PlayoutStart::Seated(Box::new(doomed_to_resolution_two())),
        &config(0),
    );
    assert!(playout.ending.is_ok(), "{}", playout.report());
    playout
        .start
        .investigators
        .get_mut(&INV)
        .expect("seated")
        .resources += 7;

    let failure = playout
        .check_replay(&config(0), 0)
        .expect_err("the replay ends somewhere else");
    assert_eq!(failure.invariant, Invariant::Replay, "{failure}");
}

#[test]
fn a_playout_past_its_step_cap_fails() {
    let playout = play(
        PlayoutStart::Seated(Box::new(doomed_to_resolution_two())),
        &PlayoutConfig {
            step_cap: 0,
            ..config(0)
        },
    );
    let failure = playout.ending.expect_err("no step was allowed");
    assert_eq!(failure.invariant, Invariant::StepCap, "{failure}");
}

#[test]
fn a_card_that_leaves_every_zone_is_a_conservation_failure_at_its_step() {
    for seed in 0..4 {
        let playout = play(
            PlayoutStart::Seated(Box::new(open_turn_under(agenda(VANISHING_AGENDA, 10)))),
            &config(seed),
        );
        let failure = playout
            .ending
            .clone()
            .expect_err("ending the Enemy phase loses the encounter card");
        assert_eq!(failure.invariant, Invariant::Conservation, "{failure}");
        assert_eq!(
            failure.step,
            playout.log.len(),
            "the failure is the logged answer whose apply lost the card",
        );
        assert_eq!(failure.action.as_ref(), playout.log.last());
        assert!(
            failure.detail.contains(LOST),
            "the failure names the card: {failure}"
        );
        assert!(
            playout.end_state.encounter_deck.is_empty(),
            "the apply that lost it is the last one played"
        );
    }
}
