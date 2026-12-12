use super::*;

/// A willpower test against 3, succeeding by `margin`.
fn succeeded(margin: i8) -> Event {
    Event::SkillTestSucceeded {
        investigator: InvestigatorId(1),
        skill: SkillKind::Willpower,
        reason: SuccessReason::Total,
        total: 3 + margin,
        difficulty: 3,
        margin,
    }
}

#[test]
fn applied_logs_the_batch_and_captures_difficulty() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        applied_at(
            0,
            vec![Event::SkillTestStarted {
                investigator: InvestigatorId(1),
                skill: SkillKind::Willpower,
                difficulty: 3,
            }],
        ),
    );
    assert_eq!(s.last_skill_test_difficulty, Some(3));
    assert_eq!(s.log.len(), 1, "the batch is logged");
}

/// Regression for #787: the reveal and the outcome can land in different
/// batches when an ST.4 effect suspends for input, and the latch carries the
/// token over.
#[test]
fn applied_latches_the_revealed_token_across_batches() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        applied_at(
            0,
            vec![Event::ChaosTokenRevealed {
                token: ChaosToken::Tablet,
                resolution: TokenResolution::Modifier(-2),
            }],
        ),
    );
    assert_eq!(
        s.last_revealed_token,
        Some(RevealedToken {
            token: ChaosToken::Tablet,
            resolution: TokenResolution::Modifier(-2),
        })
    );
    // The next batch carries the outcome and no reveal; the latch survives.
    reduce(
        &mut s,
        applied_at(
            1,
            vec![Event::SkillTestFailed {
                investigator: InvestigatorId(1),
                skill: SkillKind::Combat,
                reason: FailureReason::Total,
                total: 2,
                difficulty: 3,
                by: 1,
            }],
        ),
    );
    assert_eq!(
        s.last_revealed_token,
        Some(RevealedToken {
            token: ChaosToken::Tablet,
            resolution: TokenResolution::Modifier(-2),
        }),
        "a batch without a reveal leaves the latch alone"
    );
}

/// A test whose determination is already known draws no token at all, so the
/// previous test's token must not survive into it.
#[test]
fn a_new_test_clears_the_previous_tests_token() {
    let mut s = ClientState {
        last_revealed_token: Some(RevealedToken {
            token: ChaosToken::Tablet,
            resolution: TokenResolution::Modifier(-2),
        }),
        ..Default::default()
    };
    reduce(
        &mut s,
        applied_at(
            0,
            vec![Event::SkillTestStarted {
                investigator: InvestigatorId(1),
                skill: SkillKind::Willpower,
                difficulty: 3,
            }],
        ),
    );
    assert_eq!(
        s.last_revealed_token, None,
        "a started test clears the token the previous one drew"
    );
}

/// A batch carrying the start *and* the reveal — the common, non-suspending
/// case — still ends with the token latched.
#[test]
fn a_start_and_reveal_in_one_batch_latches_the_token() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        applied_at(
            0,
            vec![
                Event::SkillTestStarted {
                    investigator: InvestigatorId(1),
                    skill: SkillKind::Willpower,
                    difficulty: 3,
                },
                Event::ChaosTokenRevealed {
                    token: ChaosToken::Numeric(1),
                    resolution: TokenResolution::Modifier(1),
                },
            ],
        ),
    );
    assert_eq!(
        s.last_revealed_token,
        Some(RevealedToken {
            token: ChaosToken::Numeric(1),
            resolution: TokenResolution::Modifier(1),
        })
    );
}

/// The latches a client held before, from another test.
fn holding_stale_latches() -> ClientState {
    ClientState {
        last_skill_test_difficulty: Some(3),
        last_revealed_token: Some(RevealedToken {
            token: ChaosToken::Tablet,
            resolution: TokenResolution::Modifier(-2),
        }),
        last_skill_test_result: Some(succeeded(1)),
        ..Default::default()
    }
}

/// A reconnect at the acknowledge pause: the test started in one batch,
/// and its token and result arrived in the next.
#[test]
fn hello_rebuilds_the_latches_from_its_log() {
    let mut s = holding_stale_latches();
    let revealed = Event::ChaosTokenRevealed {
        token: ChaosToken::Numeric(-1),
        resolution: TokenResolution::Modifier(-1),
    };
    reduce(
        &mut s,
        hello_at(
            2,
            vec![
                LogBatch::setup(vec![Event::ScenarioStarted]),
                answered_batch(vec![started(4)]),
                answered_batch(vec![revealed, succeeded(2)]),
            ],
        ),
    );
    assert_eq!(s.last_skill_test_difficulty, Some(4));
    assert_eq!(
        s.last_revealed_token,
        Some(RevealedToken {
            token: ChaosToken::Numeric(-1),
            resolution: TokenResolution::Modifier(-1),
        })
    );
    assert_eq!(s.last_skill_test_result, Some(succeeded(2)));
}

/// A reconnect after a test ended: its result is in the log, but so is the
/// teardown, so no result shows.
#[test]
fn hello_whose_log_ends_a_test_shows_no_result() {
    let mut s = holding_stale_latches();
    reduce(
        &mut s,
        hello_at(
            2,
            vec![
                LogBatch::setup(vec![Event::ScenarioStarted]),
                answered_batch(vec![started(3), succeeded(2)]),
                answered_batch(vec![Event::SkillTestEnded {
                    investigator: InvestigatorId(1),
                }]),
            ],
        ),
    );
    assert_eq!(s.last_skill_test_result, None);
}

/// A reconnect mid-test, before the token is revealed: the difficulty
/// shows, and no token does.
#[test]
fn hello_whose_log_stops_before_the_token_shows_the_difficulty_and_no_token() {
    let mut s = holding_stale_latches();
    reduce(
        &mut s,
        hello_at(
            1,
            vec![
                LogBatch::setup(vec![Event::ScenarioStarted]),
                answered_batch(vec![started(4)]),
            ],
        ),
    );
    assert_eq!(s.last_skill_test_difficulty, Some(4));
    assert_eq!(s.last_revealed_token, None);
    assert_eq!(s.last_skill_test_result, None);
}

#[test]
fn hello_with_no_skill_test_in_its_log_clears_the_retained_latches() {
    let mut s = holding_stale_latches();
    reduce(
        &mut s,
        hello_at(0, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
    );
    assert_eq!(
        s.last_skill_test_difficulty, None,
        "Hello clears the retained difficulty"
    );
    assert_eq!(
        s.last_revealed_token, None,
        "Hello clears the retained token, so a reconnect shows no stale draw"
    );
    assert_eq!(
        s.last_skill_test_result, None,
        "and the retained result, for the same reason"
    );
}

/// Regression for #853: the resolution outlives the batch that determined it, because a
/// reaction on `SkillTestResolved` puts the acknowledge pause in a batch of
/// its own — an *empty* one, on the board that found this.
#[test]
fn applied_latches_the_resolution_across_batches() {
    let mut s = ClientState::default();
    reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
    assert_eq!(s.last_skill_test_result, Some(succeeded(0)));
    reduce(&mut s, applied_at(1, Vec::new()));
    assert_eq!(
        s.last_skill_test_result,
        Some(succeeded(0)),
        "the acknowledge pause's empty batch leaves the latch alone"
    );
}

/// ST.8 teardown releases it: past the end of its own test the result is no
/// longer the one the panel would render, and the modal's other guard — an
/// un-anchored `Confirm` (ADR 0011) — should not be all that stands between
/// a stale result and the next acknowledge-shaped pause.
#[test]
fn the_end_of_a_test_clears_its_result() {
    let mut s = ClientState::default();
    reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
    reduce(
        &mut s,
        applied_at(
            1,
            vec![Event::SkillTestEnded {
                investigator: InvestigatorId(1),
            }],
        ),
    );
    assert_eq!(s.last_skill_test_result, None);
}

/// A new test clears the previous one's result, as it clears its token: the
/// panel must never show the last one's outcome under this test's header.
#[test]
fn a_new_test_clears_the_previous_tests_result() {
    let mut s = ClientState {
        last_skill_test_result: Some(succeeded(4)),
        ..Default::default()
    };
    reduce(&mut s, applied_at(0, vec![started(2)]));
    assert_eq!(s.last_skill_test_result, None);
}

/// The batch walk is ordered, which is what lets one batch carry the end of
/// one test and the start of the next: the teardown clears, and then the new
/// test's difficulty lands rather than being wiped by an earlier-in-batch
/// event processed later.
#[test]
fn one_batch_can_end_a_test_and_start_the_next() {
    let mut s = ClientState::default();
    reduce(&mut s, applied_at(0, vec![started(3), succeeded(0)]));
    reduce(
        &mut s,
        applied_at(
            1,
            vec![
                Event::SkillTestEnded {
                    investigator: InvestigatorId(1),
                },
                started(5),
            ],
        ),
    );
    assert_eq!(
        s.last_skill_test_result, None,
        "the first test's result is gone"
    );
    assert_eq!(
        s.last_skill_test_difficulty,
        Some(5),
        "and the second test's difficulty is the live one"
    );
}
