use super::*;
use crate::TEST_REGISTRY;

/// Run the act-3 branch, assert it finished, and return its events.
fn run_act_three(state: &mut GameState) -> Vec<Event> {
    let (out, events) = test_support::run_native(
        state,
        &TEST_REGISTRY,
        defeated_with_trauma,
        &EvalContext::for_controller(InvestigatorId(1)),
    );
    assert_eq!(out, EngineOutcome::Done);
    events
}

/// The investigators given 1 physical trauma, in the order the events landed.
fn trauma_order(events: &[Event]) -> Vec<InvestigatorId> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::TraumaSuffered {
                investigator,
                kind: TraumaKind::Physical,
                amount: 1,
            } => Some(*investigator),
            _ => None,
        })
        .collect()
}

/// The investigators announced defeated, in the order the events landed.
fn defeat_order(events: &[Event]) -> Vec<InvestigatorId> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::InvestigatorEliminated { investigator, .. } => Some(*investigator),
            _ => None,
        })
        .collect()
}

/// Investigators 1 and 2, seated in that order.
fn two_investigators() -> GameState {
    GameStateBuilder::new()
        .with_registries(crate::TEST_REGISTRIES)
        .with_seat(test_support::seat(1))
        .with_seat(test_support::seat(2))
        .build()
}

/// *"If the investigators are at Act 3"* against a zero-based cursor.
#[test]
fn the_act_three_predicate_reads_the_zero_based_cursor() {
    let ctx = EvalContext::for_controller(InvestigatorId(1));
    for (act_index, expected) in [(0, false), (1, false), (ACT_THREE_INDEX, true)] {
        let state = GameStateBuilder::new()
            .with_current_act(act_index)
            .build();
        assert_eq!(
            at_act_three(&state, &REGISTRY, &ctx),
            expected,
            "act_index {act_index} (the card's Act {})",
            act_index + 1,
        );
    }
}

/// *"Each investigator that has not resigned is defeated and suffers 1 physical
/// trauma."* Everyone is defeated, by a card ability, before anyone suffers the
/// trauma. The no-resolution ending is pinned end to end in
/// `tests/integration/theyre_getting_out.rs`.
#[test]
fn the_act_three_branch_defeats_everyone_and_then_gives_each_one_trauma() {
    let (a, b) = (InvestigatorId(1), InvestigatorId(2));
    let mut state = two_investigators();

    let events = run_act_three(&mut state);

    for id in [a, b] {
        assert_eq!(
            state.investigators[&id].status,
            Status::Defeated,
            "defeated by a card ability — neither killed nor driven insane",
        );
    }
    assert_eq!(defeat_order(&events), vec![a, b]);
    assert_eq!(trauma_order(&events), vec![a, b]);
    let last_defeat = events
        .iter()
        .rposition(|e| matches!(e, Event::InvestigatorEliminated { .. }));
    let first_trauma = events
        .iter()
        .position(|e| matches!(e, Event::TraumaSuffered { .. }));
    assert!(last_defeat < first_trauma, "{events:?}");
}

/// *"Each investigator that has not resigned"*: one who has is left alone, and
/// suffers no trauma.
#[test]
fn an_investigator_who_has_resigned_is_left_alone() {
    let (a, b) = (InvestigatorId(1), InvestigatorId(2));
    let mut state = two_investigators();
    state.investigators.get_mut(&a).expect("seated").status = Status::Resigned;

    let events = run_act_three(&mut state);

    assert_eq!(state.investigators[&a].status, Status::Resigned);
    assert_eq!(defeat_order(&events), vec![b]);
    assert_eq!(trauma_order(&events), vec![b]);
}
