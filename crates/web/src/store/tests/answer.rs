use super::*;

/// [`signed_in`] as `you`, holding `outcome` as its prompt.
fn signed_in_holding(you: AccountId, outcome: EngineOutcome) -> ClientState {
    ClientState {
        outcome: Some(outcome),
        ..signed_in(you)
    }
}

/// A window several answer offering each seat one reaction, and a third
/// option offered to no one in particular.
fn offered_to_both_seats() -> EngineOutcome {
    test_support::awaiting_request(
        InputRequest::pick_single(
            "You may trigger",
            vec![
                ChoiceOption::new(OptionId(0), "Seat 1's reaction").offered_to(InvestigatorId(1)),
                ChoiceOption::new(OptionId(1), "Seat 2's reaction").offered_to(InvestigatorId(2)),
                ChoiceOption::new(OptionId(2), "Anyone's"),
            ],
        )
        .skippable()
        .answered_by(Responder::Several),
    )
}

fn answering_as(action: Option<PlayerAction>) -> Option<InvestigatorId> {
    match action? {
        PlayerAction::ResolveInput { investigator, .. } => Some(investigator),
        other => panic!("expected ResolveInput, got {other:?}"),
    }
}

/// Seat 1's skill test asks seat 1: the account holding it answers, and
/// the other account is offered nothing.
#[test]
fn only_the_account_holding_the_responder_answers_its_prompt() {
    let outcome = test_support::awaiting_confirm_input("Acknowledge");

    let holds_seat_1 = signed_in_holding(ACCOUNT_1, outcome.clone());
    assert_eq!(
        answering_as(holds_seat_1.answer(InputResponse::Confirm)),
        Some(InvestigatorId(1))
    );
    assert!(holds_seat_1.answerable_request().is_some());

    let holds_seat_2 = signed_in_holding(ACCOUNT_2, outcome);
    assert_eq!(holds_seat_2.answer(InputResponse::Confirm), None);
    assert_eq!(holds_seat_2.answerable_request(), None);
}

#[test]
fn a_client_before_its_hello_answers_for_nobody() {
    let s = holding(test_support::awaiting_confirm_input("Acknowledge"));
    assert_eq!(s.answer(InputResponse::Confirm), None);
    assert_eq!(s.answerable_request(), None);
}

/// In a window both seats answer, the account holding seat 2 is offered
/// seat 2's reaction and the option offered to no one, and its pass is
/// seat 2's.
#[test]
fn in_a_window_several_answer_an_account_is_offered_only_its_own_options() {
    let holds_seat_2 = signed_in_holding(ACCOUNT_2, offered_to_both_seats());

    let offered: Vec<OptionId> = holds_seat_2
        .answerable_request()
        .expect("the account holds an answerer")
        .options
        .iter()
        .map(|option| option.id)
        .collect();
    assert_eq!(offered, [OptionId(1), OptionId(2)]);
    assert_eq!(
        answering_as(holds_seat_2.answer(InputResponse::Skip)),
        Some(InvestigatorId(2))
    );
    assert_eq!(
        answering_as(holds_seat_2.answer(InputResponse::PickSingle(OptionId(2)))),
        Some(InvestigatorId(2))
    );
    assert_eq!(
        holds_seat_2.answer(InputResponse::PickSingle(OptionId(0))),
        None
    );
}
