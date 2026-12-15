use super::*;

#[test]
fn advance_current_act_non_terminal_bumps_cursor() {
    // The test registry serves no reverse for the act, so its advance drives
    // straight through.
    let session = at_turn_menu(seat(1))
        .with_act_deck([objective_act("a1"), objective_act("a2")])
        .session()
        .resolve(INV, &Effect::AdvanceCurrentAct);

    assert_eq!(session.state().act_index, 1);
    assert!(session.state().ending.is_none());
    session.assert_at_turn_menu(INV);
}

/// `AdvanceCurrentAct` on a **terminal** act (01110's shape) advances it
/// like any other — the cursor stays because there is no next card, and the
/// ending comes from the reverse the advance fires, not from the effect
/// (ADR 0013).
#[test]
fn advance_current_act_on_a_terminal_act_lets_its_reverse_end_the_scenario() {
    let session = at_turn_menu(seat(1))
        .with_act_deck([objective_act(test_support::terminal_code(1))])
        .session()
        .resolve(INV, &Effect::AdvanceCurrentAct);

    assert_eq!(
        session.state().act_index,
        0,
        "terminal act does not move the cursor"
    );
    assert_eq!(
        session.state().ending,
        Some(ScenarioEnding::Resolution(ResolutionId::new(1)))
    );
}

/// `Effect::ReachResolution(n)` latches `Resolution(n)` and does nothing
/// else: the DSL carries the bare printed number and the newtype conversion
/// happens here (ADR 0013). No deck is modeled, because the effect does not
/// care which card ran it.
#[test]
fn reach_resolution_latches_the_printed_resolution_point() {
    let result = at_turn_menu(seat(1))
        .session()
        .resolve(INV, &Effect::ReachResolution(3))
        .finish();

    let ending = ScenarioEnding::Resolution(ResolutionId::new(3));
    assert_eq!(result.state.ending, Some(ending));
    assert_eq!(
        result.events,
        [Event::ScenarioResolved { ending }],
        "the latch emits nothing itself: the only event is the ending's own",
    );
    assert_eq!(result.outcome, EngineOutcome::Done, "the game is over");
}

/// It latches through `end_scenario`, so a resolution point already reached
/// this scenario stands (ADR 0004's first-writer-wins).
#[test]
fn reach_resolution_does_not_overwrite_an_ending_already_latched() {
    let session = at_turn_menu(seat(1)).session().resolve(
        INV,
        &Effect::Seq(vec![Effect::ReachResolution(1), Effect::ReachResolution(2)]),
    );

    assert_eq!(
        session.state().ending,
        Some(ScenarioEnding::Resolution(ResolutionId::new(1)))
    );
}
