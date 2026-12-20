//! Resolution with no scenario module registered.
//!
//! The tests of a module's resolution live in
//! `tests/integration/resolution_module.rs`, which names its own.

use super::*;
use crate::engine::dispatch::experience;
use crate::state::{AdjustmentSource, ExperienceLine};

const ADVANCE_ACT: TurnAction = TurnAction::AdvanceAct { investigator: INV };

/// `INV`'s turn menu in a scenario no module answers to, whose current (only)
/// act is terminal — it is the only card in the deck (ADR 0013) — and whose
/// investigator holds the one clue it takes to advance it. A single
/// `AdvanceAct` flips it and its reverse latches `Resolution(1)`, which is why
/// the test registry has to be named: the reverse is an ability the
/// registry serves, not a field on the deck entry.
fn terminal_act_state() -> GameState {
    // Open the turn so `legal_actions` enumerates `AdvanceAct`.
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).clues(1))
        .open_turn(INV)
        .with_scenario_id(ScenarioId::new("unknown"))
        .with_act_deck([act(test_support::terminal_code(1), 1)])
        .build()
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

/// An adjustment is kept from the moment it is made, and names its card. No exit
/// makes one for a card, so this one is staged.
#[test]
fn a_cards_adjustment_made_during_the_game_is_counted_under_its_name() {
    let debts = CardCode::from_static("_probe_debts");
    let mut state = terminal_act_state();
    let mut events = Vec::new();
    experience::adjust_experience(
        &mut Cx::for_test(&mut state, &mut events),
        INV,
        AdjustmentSource::Card(debts.clone()),
        2,
    );

    let result = TestSession::new(state, TEST_REGISTRIES)
        .take(&ADVANCE_ACT)
        .finish();

    let earned = &result.state.scenario_result().experience()[&INV];
    assert_eq!(
        earned.lines,
        [ExperienceLine::Adjustment {
            source: AdjustmentSource::Card(debts),
            amount: 2,
        }]
    );
    assert_eq!(earned.total, 2);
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
