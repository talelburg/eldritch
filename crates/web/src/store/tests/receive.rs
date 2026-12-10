use super::*;

/// The JSON frame of a `Hello` from build `build`, carrying the event log
/// `log`.
fn hello_frame(build: &str, log: Vec<LogBatch>) -> String {
    hello_frame_of(build, sample_state(), log)
}

/// The JSON frame of a `Hello` from build `build`, carrying `state` and
/// the event log `log`.
fn hello_frame_of(build: &str, state: GameState, log: Vec<LogBatch>) -> String {
    serde_json::to_string(&ServerMessage::Hello {
        build: build.to_string(),
        you: ACCOUNT_1,
        creator: ACCOUNT_1,
        members: Vec::new(),
        assigned: Assignment::all_to(ACCOUNT_1, [InvestigatorId(1)]),
        online: BTreeSet::from([ACCOUNT_1]),
        prompt: LogPosition(0),
        state: Box::new(state),
        outcome: EngineOutcome::Done,
        log,
    })
    .expect("a Hello serializes")
}

/// A build id that is not this client's.
fn another_build() -> String {
    format!("not-{}", protocol::build_id())
}

#[test]
fn a_hello_from_this_build_connects_with_its_state() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(
            protocol::build_id(),
            vec![LogBatch::setup(vec![Event::ScenarioStarted])],
        ),
    );
    assert_eq!(received, Received::Hello);
    assert_eq!(s.status, ConnStatus::Connected);
    assert!(s.game.is_some(), "the Hello's state is reduced in");
    assert_eq!(s.log.len(), 1, "setup's events are logged");
}

/// The JSON frame of a `Hello` from this build seating one investigator
/// whose investigator card has the code `code`.
fn hello_frame_seating(code: &str) -> String {
    let mut investigator = test_support::test_investigator(1);
    investigator.investigator_card.code = CardCode::new(code);
    hello_frame_of(
        protocol::build_id(),
        GameStateBuilder::new()
            .with_investigator(investigator)
            .build(),
        vec![LogBatch::setup(vec![Event::ScenarioStarted])],
    )
}

/// Assert `frame` is refused as a version mismatch, taking nothing in.
fn assert_refused_as_skew(frame: &str) {
    let mut s = ClientState::default();
    let received = receive(&mut s, &cards::TEST_REGISTRY, frame);
    assert_eq!(received, Received::VersionMismatch);
    assert_eq!(s.status, ConnStatus::VersionMismatch);
    assert_eq!(s.game, None, "a skewed Hello's state is not taken");
    assert!(s.log.is_empty(), "a skewed Hello's events are not logged");
}

#[test]
fn a_hello_seating_an_investigator_this_corpus_lacks_is_a_version_mismatch() {
    // A dev server whose corpus gained an investigator this bundle's
    // doesn't have: the build ids agree ("dev"), the state deserializes,
    // and the board's capacity lookup would panic on the seat. The code
    // is ArkhamDB-shaped on purpose, standing in for a card from a newer
    // corpus than the test registry's.
    assert_refused_as_skew(&hello_frame_seating("99999"));
}

#[test]
fn a_hello_seating_a_card_that_is_not_an_investigator_is_a_version_mismatch() {
    // The code resolves, but to an asset (Machete 01020): the capacity
    // lookup panics on this too.
    assert_refused_as_skew(&hello_frame_seating("01020"));
}

/// The JSON frame of a `Lobby` from build `build`, created by account 1
/// with account 2 a member too, and `joined` as given.
fn lobby_frame(build: &str, joined: bool) -> String {
    let mut lobby = Lobby::new(
        ScenarioId::new("the-gathering"),
        ACCOUNT_1,
        vec![Member {
            account: ACCOUNT_1,
            display_name: "Tal".to_string(),
        }],
    );
    lobby.join(Member {
        account: AccountId(2),
        display_name: "Sam".to_string(),
    });
    serde_json::to_string(&ServerMessage::Lobby {
        build: build.to_string(),
        you: AccountId(2),
        view: lobby.view(),
        joined,
    })
    .expect("a Lobby serializes")
}

#[test]
fn a_lobby_from_this_build_shows_the_lobby() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), true),
    );
    assert_eq!(received, Received::Lobby);
    assert_eq!(s.status, ConnStatus::InLobby);
    assert_eq!(s.you, Some(AccountId(2)));
    assert_eq!(s.lobby.map(|lobby| lobby.members.len()), Some(2));
    assert!(s.joined);
}

#[test]
fn a_lobby_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(&another_build(), true),
    );
    assert_eq!(received, Received::VersionMismatch);
    assert_eq!(s.status, ConnStatus::VersionMismatch);
    assert_eq!(s.lobby, None);
}

#[test]
fn the_joined_banner_outlasts_the_lobbies_after_it() {
    let mut s = ClientState::default();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), true),
    );
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), false),
    );
    assert!(s.joined, "a later Lobby is someone else's change");
}

#[test]
fn a_hello_ends_the_lobby() {
    let mut s = ClientState::default();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), false),
    );
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(protocol::build_id(), Vec::new()),
    );
    assert_eq!(s.status, ConnStatus::Connected);
    assert_eq!(s.lobby, None);
}

#[test]
fn a_hello_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(
            &another_build(),
            vec![LogBatch::setup(vec![Event::ScenarioStarted])],
        ),
    );
    assert_eq!(received, Received::VersionMismatch);
    assert_eq!(s.status, ConnStatus::VersionMismatch);
    assert_eq!(s.game, None, "a mismatched Hello's state is not taken");
    assert!(
        s.log.is_empty(),
        "a mismatched Hello's events are not logged"
    );
}

#[test]
fn a_hello_from_another_build_is_a_version_mismatch_even_when_the_rest_does_not_parse() {
    // Another build's `state` may be any shape; only `build` is read.
    let frame = format!(
        r#"{{"hello":{{"build":"{}","prompt":"seven","state":[1,2],"novel":{{}}}}}}"#,
        another_build()
    );
    let mut s = ClientState::default();
    assert_eq!(
        receive(&mut s, &cards::TEST_REGISTRY, &frame),
        Received::VersionMismatch
    );
    assert_eq!(s.status, ConnStatus::VersionMismatch);
}

#[test]
fn a_frame_that_does_not_parse_is_a_version_mismatch() {
    let mut s = ClientState::default();
    assert_eq!(
        receive(&mut s, &cards::TEST_REGISTRY, r#"{"novel":{}}"#),
        Received::VersionMismatch
    );
    assert_eq!(s.status, ConnStatus::VersionMismatch);
}

#[test]
fn an_applied_frame_is_reduced_without_touching_the_status() {
    let mut s = ClientState {
        status: ConnStatus::Connected,
        ..ClientState::default()
    };
    let frame = serde_json::to_string(&applied_at(0, vec![Event::ScenarioStarted]))
        .expect("an Applied serializes");
    assert_eq!(
        receive(&mut s, &cards::TEST_REGISTRY, &frame),
        Received::Message
    );
    assert_eq!(s.status, ConnStatus::Connected);
    assert_eq!(s.log.len(), 1, "the Applied's batch is logged");
}
