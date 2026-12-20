use super::*;
use crate::test_support::{stock_inputs, TEST_REGISTRIES};

#[test]
fn start_scenario_advances_to_investigation_with_round_one() {
    // Starting a game opens the mulligan window; the Investigation phase
    // does NOT begin until the last mulligan completes and the scenario is
    // set up (`Appendix_III_Setting_Up_The_Game.md`: "There are no action
    // windows during setup."). Before any mulligan, active_investigator is
    // None and no PhaseStarted(Investigation) fires yet.
    //
    // The full round-1 kickoff (active investigator set, PhaseStarted
    // fired) is covered by `mulligan_completion_kicks_off_investigation_phase`
    // in `dispatch/phases/tests/investigation_phase.rs`.
    let roster = vec![RosterEntry {
        investigator: CardCode::new(test_support::TEST_INV),
        deck: vec![],
    }];
    let start_result = start_game(&stock_inputs(roster), TEST_REGISTRIES).expect("the game starts");
    let id = InvestigatorId(1);

    assert!(
        matches!(start_result.outcome, EngineOutcome::AwaitingInput { .. }),
        "the game opens at the mulligan prompt (AwaitingInput), got {:?}",
        start_result.outcome
    );
    assert_eq!(start_result.state.round, 1);
    assert_eq!(start_result.state.phase, Phase::Investigation);
    // The mulligan loop is in progress — active investigator not yet set.
    assert_eq!(
        start_result.state.current_mulligan(),
        Some(id),
        "the mulligan loop must prompt the first investigator first"
    );
    assert_eq!(
        start_result.state.active_investigator, None,
        "active investigator is not set until the mulligan loop drains"
    );
    assert_eq!(start_result.state.investigators[&id].actions_remaining, 3);

    assert_event!(start_result.events, Event::ScenarioStarted);
    // Round 1: Mythos is skipped entirely — no PhaseStarted(Mythos) or
    // PhaseEnded(Mythos) fire (`Appendix_II_Timing_and_Gameplay.md`: "During
    // the first round of the game, skip the mythos phase."; the phase
    // doesn't happen, rather than running empty).
    assert_no_event!(
        start_result.events,
        Event::PhaseStarted {
            phase: Phase::Mythos
        }
    );
    assert_no_event!(
        start_result.events,
        Event::PhaseEnded {
            phase: Phase::Mythos
        }
    );
    // PhaseStarted(Investigation) fires at mulligan completion, not here.
    assert_no_event!(
        start_result.events,
        Event::PhaseStarted {
            phase: Phase::Investigation
        }
    );

    // After the sole investigator mulligans (keeping their hand), the phase
    // begins and the first investigator in player order becomes active.
    let mulligan_result = TestSession::new(start_result.state, TEST_REGISTRIES)
        .choose_from_hand(&[])
        .finish();
    assert_eq!(
        mulligan_result.state.current_mulligan(),
        None,
        "mulligan loop must drain"
    );
    assert_eq!(
        mulligan_result.state.active_investigator,
        Some(id),
        "the first investigator in player order becomes active after mulligan window closes"
    );
    assert_event!(
        mulligan_result.events,
        Event::PhaseStarted {
            phase: Phase::Investigation
        }
    );
    // rotate emits no ActionsRemainingChanged (actions reset at Upkeep 4.2 / start_scenario seed);
    // actions_remaining == 3 is verified above via assert_eq.
}

#[test]
fn start_scenario_on_already_started_state_is_rejected() {
    // No creation inputs reach this: only a staged board can be in progress.
    // The roster check never runs, so an empty slice is enough.
    let state = GameStateBuilder::new().with_round(7).build();
    let result = seat_and_open(
        state,
        &[],
        0,
        StartingBoard::SetUpByScenario,
        TEST_REGISTRIES,
    );

    assert!(matches!(result.outcome, EngineOutcome::Rejected { .. }));
    assert_eq!(result.state.round, 7);
    assert!(result.events.is_empty());
}

#[test]
fn start_scenario_shuffles_each_deck_and_deals_initial_hand() {
    let roster = vec![RosterEntry {
        investigator: CardCode::new(test_support::TEST_INV),
        deck: make_test_deck(10),
    }];
    let result = start_game(
        &CreationInputs {
            seed: 42,
            ..stock_inputs(roster)
        },
        TEST_REGISTRIES,
    )
    .expect("the game starts");
    let id = InvestigatorId(1);

    // The deal happens before the mulligan prompt (AwaitingInput).
    assert!(matches!(
        result.outcome,
        EngineOutcome::AwaitingInput { .. }
    ));
    assert_event!(
        result.events,
        Event::DeckShuffled { investigator } if *investigator == id
    );
    assert_event!(
        result.events,
        Event::CardsDrawn { investigator, count: 5 } if *investigator == id
    );
    // Hand has 5 cards, deck has 5 left, both partitions cover the
    // original 10 cards (just shuffled).
    let inv_after = &result.state.investigators[&id];
    assert_eq!(inv_after.hand.len(), 5);
    assert_eq!(inv_after.deck.len(), 5);
    let mut all: Vec<_> = inv_after.hand.iter().chain(inv_after.deck.iter()).collect();
    all.sort();
    let mut expected: Vec<_> = make_test_deck(10).into_iter().collect();
    expected.sort();
    assert_eq!(
        all.iter().map(|c| CardCode::as_str(c)).collect::<Vec<_>>(),
        expected.iter().map(CardCode::as_str).collect::<Vec<_>>()
    );
}

#[test]
fn start_scenario_with_empty_deck_yields_empty_hand_and_no_events() {
    let roster = vec![RosterEntry {
        investigator: CardCode::new(test_support::TEST_INV),
        deck: vec![],
    }];
    let result = start_game(&stock_inputs(roster), TEST_REGISTRIES).expect("the game starts");
    let id = InvestigatorId(1);

    assert!(matches!(
        result.outcome,
        EngineOutcome::AwaitingInput { .. }
    ));
    // Empty-deck no-op shuffle: no event.
    assert_no_event!(result.events, Event::DeckShuffled { .. });
    // draw_cards still emits CardsDrawn { count: 0 } so consumers
    // see the attempt.
    assert_event!(
        result.events,
        Event::CardsDrawn { investigator, count: 0 } if *investigator == id
    );
    assert!(result.state.investigators[&id].hand.is_empty());
    assert!(result.state.investigators[&id].deck.is_empty());
}

#[test]
fn start_scenario_with_short_deck_draws_only_what_remains() {
    // Deck of 3, INITIAL_HAND_SIZE is 5: draw 3, deck empties, no
    // panic.
    let roster = vec![RosterEntry {
        investigator: CardCode::new(test_support::TEST_INV),
        deck: make_test_deck(3),
    }];
    let result = start_game(
        &CreationInputs {
            seed: 7,
            ..stock_inputs(roster)
        },
        TEST_REGISTRIES,
    )
    .expect("the game starts");
    let id = InvestigatorId(1);

    assert!(matches!(
        result.outcome,
        EngineOutcome::AwaitingInput { .. }
    ));
    assert_event!(
        result.events,
        Event::CardsDrawn { investigator, count: 3 } if *investigator == id
    );
    assert_eq!(result.state.investigators[&id].hand.len(), 3);
    assert!(result.state.investigators[&id].deck.is_empty());
}

#[test]
fn start_scenario_handles_multiple_investigators_deterministically() {
    // Three investigators seated from the roster. Roster order determines
    // id assignment (1, 2, 3 sequentially); each gets their own deck +
    // hand independently. BTreeMap iteration is sorted so shuffle order
    // is deterministic.
    let roster: Vec<RosterEntry> = [
        CardCode::new(test_support::TEST_INV),
        test_support::test_inv(2),
        test_support::test_inv(3),
    ]
    .into_iter()
    .map(|investigator| RosterEntry {
        investigator,
        deck: make_test_deck(8),
    })
    .collect();
    let result = start_game(
        &CreationInputs {
            seed: 2026,
            ..stock_inputs(roster)
        },
        TEST_REGISTRIES,
    )
    .expect("the game starts");
    assert!(matches!(
        result.outcome,
        EngineOutcome::AwaitingInput { .. }
    ));

    // Each investigator drew 5 cards and has 3 left in deck.
    let ids = [InvestigatorId(1), InvestigatorId(2), InvestigatorId(3)];
    for id in ids {
        let inv_after = &result.state.investigators[&id];
        assert_eq!(inv_after.hand.len(), 5);
        assert_eq!(inv_after.deck.len(), 3);
    }
    // Each emitted CardsDrawn { count: 5 }.
    assert_event_count!(result.events, 3, Event::CardsDrawn { count: 5, .. });
}

#[test]
fn a_game_opens_at_its_first_mulligan_in_round_one() {
    let roster = vec![RosterEntry {
        investigator: CardCode::new(test_support::TEST_INV),
        deck: vec![],
    }];

    let result = start_game(&stock_inputs(roster), TEST_REGISTRIES).expect("the game starts");

    assert!(
        matches!(result.outcome, EngineOutcome::AwaitingInput { .. }),
        "the game opens at the mulligan prompt, got {:?}",
        result.outcome
    );
    assert_eq!(result.state.round, 1);
    assert!(result.state.investigators.contains_key(&InvestigatorId(1)));
}

#[test]
fn an_unknown_investigator_code_is_refused() {
    let roster = vec![RosterEntry {
        investigator: CardCode::new("99999"),
        deck: vec![],
    }];

    let refusal = start_game(&stock_inputs(roster), TEST_REGISTRIES).expect_err("refused");

    assert_eq!(
        refusal,
        StartRefusal::Seating("unknown investigator code 99999".to_owned())
    );
}
