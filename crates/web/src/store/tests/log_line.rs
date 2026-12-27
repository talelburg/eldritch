use game_core::test_support::seat;

use super::*;

/// The game the tests below log from: Roland Banks and Wendy Adams.
fn rolands_and_wendys_game() -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001"))
        .with_seat(seat(2).as_card("01005"))
        .build()
}

/// What the event log prints for `event`, arrived in an `Applied`.
fn line(event: Event) -> LogLine {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::Applied(Applied {
            state: Box::new(rolands_and_wendys_game()),
            events: vec![event],
            ..applied(1, Answered::Confirm)
        }),
    );
    s.log_line(&s.log[0].events[0])
}

/// Wendy tests willpower 4 against 3 and automatically succeeds: 4 vs 0.
fn wendys_automatic_success() -> Event {
    Event::SkillTestSucceeded {
        investigator: InvestigatorId(2),
        skill: SkillKind::Willpower,
        reason: SuccessReason::AutoSuccess,
        total: 4,
        difficulty: 0,
        margin: 4,
    }
}

#[test]
fn a_success_reads_as_its_performer_skill_total_difficulty_and_margin() {
    assert_eq!(
        line(Event::SkillTestSucceeded {
            investigator: InvestigatorId(1),
            skill: SkillKind::Combat,
            reason: SuccessReason::Total,
            total: 3,
            difficulty: 2,
            margin: 1,
        }),
        LogLine::SkillTest(SkillLine::new(
            "Roland Banks — ",
            SkillKind::Combat,
            " total 3 vs difficulty 2, succeeded by 1"
        ))
    );
}

#[test]
fn a_failure_reads_as_its_performer_skill_total_difficulty_and_margin() {
    assert_eq!(
        line(Event::SkillTestFailed {
            investigator: InvestigatorId(1),
            skill: SkillKind::Combat,
            reason: FailureReason::Total,
            total: 1,
            difficulty: 2,
            by: 1,
        }),
        LogLine::SkillTest(SkillLine::new(
            "Roland Banks — ",
            SkillKind::Combat,
            " total 1 vs difficulty 2, failed by 1"
        ))
    );
}

#[test]
fn an_automatic_failure_is_marked() {
    assert_eq!(
        line(Event::SkillTestFailed {
            investigator: InvestigatorId(1),
            skill: SkillKind::Combat,
            reason: FailureReason::AutoFail,
            total: 0,
            difficulty: 2,
            by: 2,
        }),
        LogLine::SkillTest(SkillLine::new(
            "Roland Banks — ",
            SkillKind::Combat,
            " total 0 vs difficulty 2, failed by 2 (auto-fail)"
        ))
    );
}

/// Seat 1 answered the batch, and the line still names Wendy, who performed
/// the test.
#[test]
fn an_automatic_success_is_marked() {
    assert_eq!(
        line(wendys_automatic_success()),
        LogLine::SkillTest(SkillLine::new(
            "Wendy Adams — ",
            SkillKind::Willpower,
            " total 4 vs difficulty 0, succeeded by 4 (auto-success)"
        ))
    );
}

/// A card's name ends in an "s" or it doesn't, and a test may be named after no
/// card.
#[test]
fn a_waiting_test_reads_as_its_card_and_what_it_waits_for() {
    for (code, until, words) in [
        (
            Some("01150"),
            SkillTestWait::Action,
            "Arkham Woods' test waits until this action is finished",
        ),
        (
            Some("01164"),
            SkillTestWait::Test,
            "Frozen in Fear's test waits until this skill test is finished",
        ),
        (
            None,
            SkillTestWait::Action,
            "A skill test waits until this action is finished",
        ),
    ] {
        assert_eq!(
            line(Event::SkillTestWaiting {
                investigator: InvestigatorId(2),
                code: code.map(CardCode::new),
                until,
            }),
            LogLine::Text(words.into())
        );
    }
}

/// A reconnect's `Hello` carries the log again, and the line reads the same.
#[test]
fn a_line_arrived_through_hello_reads_as_it_did_through_applied() {
    let mut s = ClientState::default();
    let mut hello = hello_at(1, vec![answered_batch(vec![wendys_automatic_success()])]);
    if let ServerMessage::Hello { state, .. } = &mut hello {
        **state = rolands_and_wendys_game();
    }
    reduce(&mut s, hello);
    assert_eq!(
        s.log_line(&s.log[0].events[0]),
        line(wendys_automatic_success())
    );
}

/// The engine sets aside a weakness drawn into a mulligan's redraw, so
/// `WeaknessSetAside` also arrives in an answer's batch, not only in
/// Start's: it is masked there too, for an account not holding seat 1.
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
        assert_eq!(
            s.log_line(&s.log[0].events[0]),
            LogLine::Text(line.into()),
            "as {you:?}"
        );
    }
}
