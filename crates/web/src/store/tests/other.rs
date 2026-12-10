use super::*;

/// The engine sets aside a weakness drawn into a mulligan's redraw, so
/// `WeaknessSetAside` also arrives in an answer's batch, not only in
/// setup's: it is masked there too, for an account not holding seat 1.
#[test]
fn a_weakness_set_aside_in_a_mulligan_batch_is_masked_for_another_account() {
    let weakness = Event::WeaknessSetAside {
        investigator: InvestigatorId(1),
        // Cover Up, a weakness.
        code: CardCode::new("01007"),
    };
    for (you, line) in [
        (
            ACCOUNT_1,
            "WeaknessSetAside { investigator: InvestigatorId(1), code: CardCode(\"01007\") }",
        ),
        (
            ACCOUNT_2,
            "WeaknessSetAside { investigator: InvestigatorId(1), code: <hidden> }",
        ),
    ] {
        let mut s = signed_in(you);
        reduce(
            &mut s,
            ServerMessage::Applied(Applied {
                events: vec![weakness.clone()],
                ..applied(
                    1,
                    Answered::PickMultiple {
                        picking: MultiPick::Mulligan,
                        labels: vec!["Guts".into()],
                        hidden: true,
                    },
                )
            }),
        );
        assert_eq!(s.log.len(), 1, "one batch logged");
        assert_eq!(s.log_line(&s.log[0].events[0]), line, "as {you:?}");
    }
}

#[test]
fn a_failed_create_on_your_games_says_so_and_keeps_the_page() {
    let mut state = ClientState {
        status: ConnStatus::Home,
        ..ClientState::default()
    };
    state.create_failed();
    assert_eq!(
        state.toast.as_deref(),
        Some("Couldn't create a game, try again.")
    );
    assert_eq!(state.status, ConnStatus::Home);
}
