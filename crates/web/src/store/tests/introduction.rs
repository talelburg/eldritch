//! When the scenario introduction's overlay opens, stays and closes.
//!
//! Seat 1 leads and is [`ACCOUNT_1`]'s, and seat 2 is [`ACCOUNT_2`]'s. The game
//! stops at two mulligans, then at the lead's prompt to start setup.

use game_core::creation::CreationInputs;
use game_core::engine;
use game_core::test_support::TestSession;

use super::*;

/// An account holding no investigator.
const VIEWER: AccountId = AccountId(9);

const EVERYONE: [AccountId; 3] = [ACCOUNT_1, ACCOUNT_2, VIEWER];

/// The game as Start leaves it, at the first mulligan.
fn at_the_first_mulligan() -> TestSession {
    let roster = (1..=2).map(|n| test_support::roster_entry(test_support::test_inv(n), vec![]));
    let inputs = CreationInputs {
        interactive_acknowledge: true,
        ..test_support::stock_inputs(roster.collect())
    };
    let started =
        engine::start_game(&inputs, test_support::TEST_REGISTRIES).expect("the game starts");
    TestSession::new(started.state, test_support::TEST_REGISTRIES)
}

fn at_the_last_mulligan() -> TestSession {
    at_the_first_mulligan().choose_from_hand(&[])
}

fn awaiting_setup() -> TestSession {
    at_the_last_mulligan().choose_from_hand(&[])
}

fn in_round_one() -> TestSession {
    awaiting_setup().confirm()
}

/// The event log of a game whose Start emitted one event, after `answers`
/// answers.
fn log_after(answers: usize) -> Vec<LogBatch> {
    let start = LogBatch::start(vec![Event::ScenarioStarted]);
    [vec![start], vec![answered_batch(vec![]); answers]].concat()
}

/// Fold `message` into `s` as its frame arriving does.
fn arrives(s: &mut ClientState, message: &ServerMessage) {
    let frame = serde_json::to_string(message).expect("a message serializes");
    assert_ne!(
        receive(s, &test_support::TEST_REGISTRY, &frame),
        Received::VersionMismatch
    );
}

/// `s` connects as `you` to the game resting at `session`, whose event log is
/// `log`.
fn connects_to(s: &mut ClientState, you: AccountId, session: &TestSession, log: Vec<LogBatch>) {
    connects_to_assigned(s, you, session, log, signed_in(you).assigned);
}

/// [`connects_to`], with the investigators now assigned as `assigned`.
fn connects_to_assigned(
    s: &mut ClientState,
    you: AccountId,
    session: &TestSession,
    log: Vec<LogBatch>,
    assigned: Assignment,
) {
    let prompt = i64::try_from(log.len()).expect("a short log") - 1;
    arrives(
        s,
        &ServerMessage::Hello {
            build: protocol::build_id().to_string(),
            you,
            creator: ACCOUNT_1,
            members: Vec::new(),
            assigned,
            online: BTreeSet::from(EVERYONE),
            prompt: LogPosition(prompt),
            state: Box::new(session.state().clone()),
            outcome: test_support::awaiting_request(session.prompt().clone()),
            log,
            campaign: a_campaign(),
        },
    );
}

/// A client of `you` that has just opened the link while the game rests at
/// `session`, `answers` answers in.
fn opened_by(you: AccountId, session: &TestSession, answers: usize) -> ClientState {
    let mut s = ClientState::default();
    connects_to(&mut s, you, session, log_after(answers));
    s
}

/// The answer to `s`'s prompt arrives, leaving the game at `state` with
/// `outcome`.
fn answer_leaves(s: &mut ClientState, state: &GameState, outcome: EngineOutcome) {
    let applied = Applied {
        answered: s.prompt,
        prompt: LogPosition(s.prompt.0 + 1),
        state: Box::new(state.clone()),
        outcome,
        ..applied(1, Answered::Confirm)
    };
    arrives(s, &ServerMessage::Applied(applied));
}

/// [`answer_leaves`], with the game resting at `session`.
fn answer_reaches(s: &mut ClientState, session: &TestSession) {
    let outcome = test_support::awaiting_request(session.prompt().clone());
    answer_leaves(s, session.state(), outcome);
}

/// The connection of `s` drops.
fn drops(s: &mut ClientState) {
    s.status = s.status.retrying_after(SocketEnding::Disconnected);
}

#[test]
fn it_opens_for_everyone_on_the_answer_that_settles_the_last_hand_and_not_before() {
    for you in EVERYONE {
        let mut s = opened_by(you, &at_the_first_mulligan(), 0);
        assert!(!s.introduction.open);
        answer_reaches(&mut s, &at_the_last_mulligan());
        assert!(!s.introduction.open, "a hand is still to be kept");

        answer_reaches(&mut s, &awaiting_setup());
        assert!(s.introduction.open);
    }
}

#[test]
fn opening_the_link_opens_it_while_the_game_awaits_setup_and_not_later() {
    for you in EVERYONE {
        assert!(opened_by(you, &awaiting_setup(), 2).introduction.open);
        assert!(!opened_by(you, &in_round_one(), 3).introduction.open);
    }
}

#[test]
fn the_leads_confirm_closes_the_leads_copy_and_no_one_elses() {
    for (you, stays) in [(ACCOUNT_1, false), (ACCOUNT_2, true), (VIEWER, true)] {
        let mut s = opened_by(you, &awaiting_setup(), 2);
        answer_reaches(&mut s, &in_round_one());
        assert_eq!(s.introduction.open, stays, "{you:?}");
    }
}

#[test]
fn a_copy_closed_early_stays_closed_when_setup_starts() {
    let mut s = opened_by(ACCOUNT_2, &awaiting_setup(), 2);
    s.introduction.open = false;
    answer_reaches(&mut s, &in_round_one());
    assert!(!s.introduction.open);
}

/// A copy the lead reads again during the scenario is theirs to close.
#[test]
fn a_later_answer_leaves_a_copy_the_lead_reopened() {
    let mut s = opened_by(ACCOUNT_1, &in_round_one(), 3);
    s.introduction.open = true;
    answer_reaches(&mut s, &in_round_one());
    assert!(s.introduction.open);
}

#[test]
fn a_refused_setup_leaves_the_leads_copy_open() {
    for refusal in [
        Refusal::Engine("setup failed".into()),
        Refusal::Failed,
        Refusal::Panicked,
    ] {
        let mut s = opened_by(ACCOUNT_1, &awaiting_setup(), 2);
        arrives(&mut s, &ServerMessage::Rejected(refusal));
        assert!(s.introduction.open);
    }
}

#[test]
fn a_dropped_connection_leaves_it_open_or_closed_as_it_was() {
    for open in [true, false] {
        let mut s = opened_by(ACCOUNT_2, &awaiting_setup(), 2);
        s.introduction.open = open;
        drops(&mut s);
        assert_eq!(s.introduction.open, open);
        connects_to(&mut s, ACCOUNT_2, &awaiting_setup(), log_after(2));
        assert_eq!(s.introduction.open, open);

        drops(&mut s);
        connects_to(&mut s, ACCOUNT_2, &in_round_one(), log_after(3));
        assert_eq!(s.introduction.open, open, "setup started meanwhile");
    }
}

/// The lead's connection dropped after they pressed the button, or they pressed
/// it in another tab.
#[test]
fn a_reconnect_after_setup_started_closes_the_leads_copy() {
    let mut s = opened_by(ACCOUNT_1, &awaiting_setup(), 2);
    drops(&mut s);
    connects_to(&mut s, ACCOUNT_1, &in_round_one(), log_after(3));
    assert!(!s.introduction.open);
}

/// Account 1 started setup, and then the lead was reassigned to account 2.
#[test]
fn a_reconnect_leaves_the_copy_of_whoever_was_given_the_lead_after_setup_started() {
    let mut s = opened_by(ACCOUNT_2, &awaiting_setup(), 2);
    drops(&mut s);
    let both = Assignment::all_to(ACCOUNT_2, [InvestigatorId(1), InvestigatorId(2)]);
    connects_to_assigned(&mut s, ACCOUNT_2, &in_round_one(), log_after(3), both);
    assert!(s.introduction.open);
}

#[test]
fn a_client_away_since_the_mulligans_has_it_opened_only_while_the_game_awaits_setup() {
    for (session, answers, opens) in [(awaiting_setup(), 2, true), (in_round_one(), 3, false)] {
        let mut s = opened_by(ACCOUNT_2, &at_the_last_mulligan(), 1);
        drops(&mut s);
        connects_to(&mut s, ACCOUNT_2, &session, log_after(answers));
        assert_eq!(s.introduction.open, opens);
    }
}

/// The game was abandoned and another started while this client was away, so it
/// saw no campaign page between them.
#[test]
fn another_games_introduction_opens_by_the_same_rule_whatever_became_of_the_last_ones() {
    let another = |answers| {
        let start = LogBatch::start(vec![Event::EncounterDeckShuffled]);
        [vec![start], vec![answered_batch(vec![]); answers]].concat()
    };
    for (session, answers, opens) in [(awaiting_setup(), 2, true), (in_round_one(), 3, false)] {
        for was_open in [true, false] {
            let mut s = opened_by(ACCOUNT_2, &awaiting_setup(), 2);
            s.introduction.open = was_open;
            drops(&mut s);
            connects_to(&mut s, ACCOUNT_2, &session, another(answers));
            assert_eq!(s.introduction.open, opens);
        }
    }
}

#[test]
fn reaching_an_ending_closes_every_copy() {
    let mut ending = in_round_one().state().clone();
    ending.ending = Some(ScenarioEnding::NoResolution);
    let resolving = test_support::awaiting_request(InputRequest::confirm("Continue"));
    for you in EVERYONE {
        let mut s = opened_by(you, &in_round_one(), 3);
        s.introduction.open = true;
        answer_leaves(&mut s, &ending, resolving.clone());
        assert!(!s.introduction.open);
    }
}
