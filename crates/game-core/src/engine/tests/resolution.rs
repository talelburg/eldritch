//! Resolution with no scenario module registered.
//!
//! The tests of a module's resolution live in
//! `tests/integration/resolution_module.rs`, which names its own.

use card_dsl::dsl;

use super::*;
use crate::state::{AdjustmentSource, ExperienceLine};
use crate::test_support::MockRegistry;

const ADVANCE_ACT: TurnAction = TurnAction::AdvanceAct { investigator: INV };

/// `INV`'s turn menu in a scenario no module answers to, whose current (only)
/// act is terminal — it is the only card in the deck (ADR 0013) — and whose
/// investigator holds the one clue it takes to advance it. A single
/// `AdvanceAct` flips it and its reverse latches `Resolution(1)`, which is why
/// the test registry has to be named: the reverse is an ability the
/// registry serves, not a field on the deck entry.
fn terminal_act_state() -> GameState {
    terminal_act_board(seat(1).clues(1)).build()
}

/// The board [`terminal_act_state`] builds, with `investigator` in `INV`'s seat.
fn terminal_act_board(investigator: Seat) -> GameStateBuilder {
    // Open the turn so `legal_actions` enumerates `AdvanceAct`.
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .open_turn(INV)
        .with_scenario_id(ScenarioId::new("unknown"))
        .with_act_deck([act(test_support::terminal_code(1), 1)])
}

#[test]
fn resolution_event_fires_without_a_registered_module() {
    // No module registered for the scenario: the event still fires
    // (the ending is engine state), and there is no resolution to run.
    let result = TestSession::new(terminal_act_state(), TEST_REGISTRIES)
        .take(&ADVANCE_ACT)
        .finish();
    assert_eq!(
        result.outcome,
        EngineOutcome::Done,
        "the scenario has ended"
    );
    assert_event!(result.events, Event::ScenarioResolved { .. });
}

#[test]
fn game_end_is_a_noop_without_a_game_end_ability_in_play() {
    // The GameEnd condition is emitted at resolution but is a
    // no-op with no card in play carrying a GameEnd ability: the resolution
    // still fires, and no TraumaSuffered is emitted.
    let result = TestSession::new(terminal_act_state(), TEST_REGISTRIES)
        .take(&ADVANCE_ACT)
        .finish();
    assert_event!(result.events, Event::ScenarioResolved { .. });
    assert_no_event!(result.events, Event::TraumaSuffered { .. });
}

/// A card whose `[fast]` ability has you earn 3 more experience.
const PROBE: CardCode = CardCode::from_static("_probe_experience");

fn earn_three(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    cx.adjust_experience(ctx.controller, 3);
    EngineOutcome::Done
}

/// The test registries, and [`PROBE`].
fn registries_with_probe() -> Registries {
    Registries {
        cards: MockRegistry::new()
            .with_abilities(PROBE, || {
                vec![dsl::activated(
                    0,
                    vec![],
                    dsl::native("_probe_experience:earn"),
                )]
            })
            .with_native_effect("_probe_experience:earn", earn_three)
            .build(),
        ..TEST_REGISTRIES
    }
}

/// A card's adjustment is kept from the moment it is made, and the engine names
/// the line after the card whose effect is resolving.
#[test]
fn a_cards_adjustment_made_during_the_game_is_counted_under_its_name() {
    let session = terminal_act_board(seat(1).clues(1).threat_area([PROBE]))
        .with_registries(registries_with_probe())
        .session()
        .activate(INV, PROBE, 0);
    let line = ExperienceLine::Adjustment {
        source: AdjustmentSource::Card(PROBE),
        amount: 3,
    };
    let earned = &session.state().scenario_result().experience()[&INV];
    assert_eq!(earned.lines, [line.clone()]);
    assert_eq!(earned.total, 0, "not counted yet");

    let result = session.take(&ADVANCE_ACT).finish();
    let earned = &result.state.scenario_result().experience()[&INV];
    assert_eq!(earned.lines, [line]);
    assert_eq!(earned.total, 3);
}

/// An adjustment is named after a card, so an effect that no card originates
/// can't make one.
#[test]
#[should_panic(expected = "adjust_experience: the effect's origin must be a card")]
fn an_effect_no_card_originates_cannot_adjust_experience() {
    drop(
        terminal_act_board(seat(1).clues(1))
            .with_registries(registries_with_probe())
            .session()
            .resolve(INV, &dsl::native("_probe_experience:earn")),
    );
}

/// A card gets into the victory display by the victory its metadata prints, so
/// one the registry can't name is a fault, not a card worth nothing.
#[test]
#[should_panic(expected = "count_experience: the card registry must know _probe_unknown")]
fn a_card_in_the_victory_display_the_registry_does_not_know_is_a_fault() {
    let mut state = terminal_act_state();
    state
        .victory_display
        .push(CardCode::from_static("_probe_unknown"));
    drop(TestSession::new(state, TEST_REGISTRIES).take(&ADVANCE_ACT));
}

#[test]
fn a_known_card_that_prints_no_victory_gives_no_line() {
    let mut state = terminal_act_state();
    state
        .victory_display
        .push(CardCode::from_static(test_support::TEST_INV));
    let result = TestSession::new(state, TEST_REGISTRIES)
        .take(&ADVANCE_ACT)
        .finish();
    assert_eq!(result.outcome, EngineOutcome::Done);
    assert!(result.state.scenario_result().experience().is_empty());
}
