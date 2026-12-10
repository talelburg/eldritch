use super::*;

#[test]
fn hello_names_this_account_and_who_holds_each_investigator() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(0, Vec::new()));
    assert_eq!(s.you, Some(ACCOUNT_1));
    assert_eq!(s.assigned.holder(InvestigatorId(1)), Some(ACCOUNT_1));
    assert!(s.holds(InvestigatorId(1)));
}

#[test]
fn hello_says_which_accounts_are_online() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(0, Vec::new()));
    assert!(s.is_online(ACCOUNT_1));
    assert!(!s.is_online(ACCOUNT_2));
}

#[test]
fn presence_replaces_the_accounts_online() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(0, Vec::new()));
    reduce(&mut s, ServerMessage::Presence(BTreeSet::from([ACCOUNT_2])));
    assert!(!s.is_online(ACCOUNT_1));
    assert!(s.is_online(ACCOUNT_2));
}

#[test]
fn hello_sets_game_and_clears_rejection() {
    let mut s = ClientState {
        last_rejection: Some("stale".into()),
        ..Default::default()
    };
    reduce(&mut s, hello_at(0, Vec::new()));
    assert!(s.game.is_some());
    assert_eq!(s.outcome, Some(EngineOutcome::Done));
    assert_eq!(s.last_rejection, None);
}

#[test]
fn applied_updates_game_and_outcome() {
    // Seed a pending rejection to prove Applied leaves it untouched
    // (only Hello clears it).
    let mut s = ClientState {
        last_rejection: Some("stale".into()),
        ..Default::default()
    };
    reduce(&mut s, applied_at(0, Vec::new()));
    assert!(s.game.is_some());
    assert_eq!(s.outcome, Some(EngineOutcome::Done));
    assert_eq!(s.last_rejection.as_deref(), Some("stale"));
}

#[test]
fn hello_names_the_prompt_every_submit_answers() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(7, Vec::new()));
    assert_eq!(s.prompt, LogPosition(7));
}

#[test]
fn an_applied_moves_the_prompt_on() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(7, Vec::new()));
    reduce(&mut s, applied_at(7, Vec::new()));
    assert_eq!(s.prompt, LogPosition(8));
}

/// The attach race: a socket can be sent an `Applied` its `Hello` already
/// includes.
#[test]
fn an_applied_the_hello_already_included_is_not_logged_twice() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        hello_at(3, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
    );
    let before = s.clone();

    reduce(&mut s, applied_at(2, vec![Event::ScenarioStarted]));

    assert_eq!(s, before, "the Applied for position 2 is dropped");
}

#[test]
fn applied_logs_its_events_under_the_header() {
    let mut s = ClientState::default();
    reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
    assert_eq!(s.log.len(), 1);
    assert_eq!(s.log[0].events, vec![Event::ScenarioStarted]);
}

#[test]
fn consecutive_applied_accumulate_in_order() {
    let mut s = ClientState::default();
    reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
    reduce(&mut s, applied_at(1, Vec::new()));
    let events: Vec<usize> = s.log.iter().map(|b| b.events.len()).collect();
    assert_eq!(events, vec![1, 0]);
}

#[test]
fn rejected_pushes_no_batch() {
    let mut s = ClientState::default();
    reduce(
        &mut s,
        ServerMessage::Rejected(Refusal::Engine("nope".into())),
    );
    assert!(s.log.is_empty(), "rejection pushes no batch");
}

#[test]
fn hello_with_an_empty_log_clears_the_held_log() {
    let mut s = ClientState::default();
    s.log.push(answered_batch(Vec::new()));
    reduce(&mut s, hello_at(0, Vec::new()));
    assert!(s.log.is_empty());
}

#[test]
fn hello_installs_its_log_setups_batch_first() {
    let mut s = ClientState::default();
    let log = vec![
        LogBatch::setup(vec![Event::ScenarioStarted]),
        answered_batch(vec![started(2)]),
    ];
    reduce(&mut s, hello_at(1, log.clone()));
    assert_eq!(s.log, log);
}

/// The client installs the log as sent: an empty setup batch stays, as
/// the server sent it.
#[test]
fn hello_with_an_empty_setup_batch_installs_it_as_sent() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(0, vec![LogBatch::setup(Vec::new())]));
    assert_eq!(s.log, vec![LogBatch::setup(Vec::new())]);
}

#[test]
fn hello_replaces_the_held_log_rather_than_appending_to_it() {
    let mut s = ClientState::default();
    // Seed a prior action batch.
    s.log.push(answered_batch(vec![started(5)]));
    reduce(
        &mut s,
        hello_at(0, vec![LogBatch::setup(vec![Event::ScenarioStarted])]),
    );
    assert_eq!(s.log, vec![LogBatch::setup(vec![Event::ScenarioStarted])]);
}

/// A `Hello` of the same length as the log held is still another log, so
/// its rows are told apart from the held ones by the epoch.
#[test]
fn hello_starts_a_new_log_epoch_even_at_the_held_length() {
    let mut s = ClientState::default();
    s.log.push(answered_batch(vec![started(5)]));
    let before = s.log_epoch;
    reduce(&mut s, hello_at(0, vec![answered_batch(vec![started(2)])]));
    assert_ne!(s.log_epoch, before);
}

#[test]
fn applied_extends_the_log_within_its_epoch() {
    let mut s = ClientState::default();
    reduce(&mut s, hello_at(0, Vec::new()));
    let epoch = s.log_epoch;
    reduce(&mut s, applied_at(0, vec![Event::ScenarioStarted]));
    assert_eq!(s.log_epoch, epoch);
}
