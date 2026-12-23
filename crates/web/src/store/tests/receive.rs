use std::collections::BTreeMap;

use cards::decklist::Decklist;
use protocol::campaign_page::{Ahead, NextScenario};
use protocol::lobby::ImportedDeck;

use super::*;

/// The JSON frame of a `Hello` from build `build`, carrying the event log
/// `log`.
pub(super) fn hello_frame(build: &str, log: Vec<LogBatch>) -> String {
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
        campaign: a_campaign(),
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
            vec![LogBatch::start(vec![Event::ScenarioStarted])],
        ),
    );
    assert_eq!(received, Received::Hello);
    assert_eq!(s.screen, Screen::Board);
    assert_eq!(s.status, ConnStatus::Connected);
    assert!(s.game.is_some(), "the Hello's state is reduced in");
    assert_eq!(s.log.len(), 1, "Start's events are logged");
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
        vec![LogBatch::start(vec![Event::ScenarioStarted])],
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
pub(super) fn lobby_frame(build: &str, joined: bool) -> String {
    let mut lobby = Lobby::new(
        scenarios::night_of_the_zealot::CAMPAIGN.id.to_string(),
        ScenarioId::new("the-gathering"),
        Membership::new(
            ACCOUNT_1,
            vec![Member {
                account: ACCOUNT_1,
                display_name: "Tal".to_string(),
            }],
        ),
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
    assert_eq!(s.screen, Screen::Lobby);
    assert_eq!(s.status, ConnStatus::Connected);
    assert_eq!(s.you, Some(AccountId(2)));
    assert_eq!(s.lobby.map(|lobby| lobby.membership.members.len()), Some(2));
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
    assert_eq!(s.screen, Screen::Board);
    assert_eq!(s.status, ConnStatus::Connected);
    assert_eq!(s.lobby, None);
}

/// A client whose lobby was up when its connection dropped.
fn dropped_in_the_lobby() -> ClientState {
    let mut s = ClientState::default();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), false),
    );
    s.status = s.status.retrying_after(SocketEnding::Disconnected);
    s
}

#[test]
fn a_dropped_lobby_stays_up_locked_until_the_next_lobby() {
    let mut s = dropped_in_the_lobby();
    assert_eq!(s.screen, Screen::Lobby);
    assert!(s.lobby.is_some(), "the lobby is still there to show");
    assert!(s.locks(Screen::Lobby));
    assert_eq!(s.lock_banner(), Some("Reconnecting…"));

    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), false),
    );
    assert_eq!(s.screen, Screen::Lobby);
    assert!(!s.locks(Screen::Lobby));
    assert_eq!(s.lock_banner(), None);
}

#[test]
fn a_lobby_that_started_while_this_client_was_away_opens_as_the_board() {
    let mut s = dropped_in_the_lobby();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(protocol::build_id(), Vec::new()),
    );
    assert_eq!(s.screen, Screen::Board);
    assert!(!s.locks(Screen::Board));
    assert_eq!(s.lock_banner(), None);
}

/// The JSON frame of a `CampaignPage` from build `build`, of the campaign
/// account 1 created and began with Sam's (account 2's) Daisy, sent to Sam
/// with `joined` as given.
pub(super) fn page_frame(build: &str, joined: bool) -> String {
    let mut lobby = Lobby::new(
        scenarios::night_of_the_zealot::CAMPAIGN.id.to_string(),
        ScenarioId::new("the-gathering"),
        Membership::new(
            ACCOUNT_1,
            vec![Member {
                account: ACCOUNT_1,
                display_name: "Tal".to_string(),
            }],
        ),
    );
    lobby.join(Member {
        account: AccountId(2),
        display_name: "Sam".to_string(),
    });
    let daisy = CardCode::new("01002");
    let deck = ImportedDeck {
        name: "Daisy's deck".to_string(),
        link: None,
        decklist: Decklist {
            investigator: daisy.clone(),
            cards: BTreeMap::from([(CardCode::new("01086"), 2)]),
            taboo: None,
            notes: Vec::new(),
            warnings: Vec::new(),
        },
    };
    lobby
        .import(AccountId(2), None, deck)
        .expect("Daisy is free");
    lobby
        .set_ready(AccountId(2), &daisy, true)
        .expect("Sam holds Daisy");
    let page = lobby
        .begin(
            ACCOUNT_1,
            0,
            true,
            scenarios::night_of_the_zealot::CAMPAIGN.new_standard_record(),
            cards::weakness_pool::weakness_pool(),
            |_| 0,
        )
        .expect("Tal may begin");
    serde_json::to_string(&ServerMessage::CampaignPage {
        build: build.to_string(),
        you: AccountId(2),
        view: page.view(),
        joined,
    })
    .expect("a CampaignPage serializes")
}

#[test]
fn a_campaign_page_from_this_build_shows_the_page_and_ends_the_lobby() {
    let mut s = ClientState::default();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &lobby_frame(protocol::build_id(), true),
    );
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &page_frame(protocol::build_id(), false),
    );
    assert_eq!(received, Received::CampaignPage);
    assert_eq!(s.screen, Screen::CampaignPage);
    assert_eq!(s.status, ConnStatus::Connected);
    assert_eq!(s.lobby, None);
    assert_eq!(
        s.campaign_page.map(|page| page.investigators.len()),
        Some(1)
    );
    assert!(
        !s.joined,
        "the page's own first frame says whether opening it joined"
    );
}

#[test]
fn a_campaign_page_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &page_frame(&another_build(), true),
    );
    assert_eq!(received, Received::VersionMismatch);
    assert_eq!(s.status, ConnStatus::VersionMismatch);
    assert_eq!(s.campaign_page, None);
}

/// A client whose campaign page was up when its connection dropped.
fn dropped_on_the_campaign_page() -> ClientState {
    let mut s = ClientState::default();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &page_frame(protocol::build_id(), false),
    );
    s.status = s.status.retrying_after(SocketEnding::Disconnected);
    s
}

#[test]
fn a_dropped_campaign_page_stays_up_locked_until_the_next_page() {
    let mut s = dropped_on_the_campaign_page();
    assert_eq!(s.screen, Screen::CampaignPage);
    assert!(s.campaign_page.is_some(), "the page is still there to show");
    assert!(s.locks(Screen::CampaignPage));
    assert_eq!(s.lock_banner(), Some("Reconnecting…"));

    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &page_frame(protocol::build_id(), false),
    );
    assert!(!s.locks(Screen::CampaignPage));
    assert_eq!(s.lock_banner(), None);
}

#[test]
fn a_hello_after_the_lobby_shows_no_start_strip() {
    let mut s = dropped_in_the_lobby();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(protocol::build_id(), Vec::new()),
    );
    assert_eq!(s.start_strip, None, "Start is pressed on the campaign page");
}

#[test]
fn the_start_strip_names_a_holder_who_joined_while_this_client_was_away() {
    let mut s = dropped_on_the_campaign_page();
    let alex = Member {
        account: AccountId(3),
        display_name: "Alex".to_string(),
    };
    let hello = ServerMessage::Hello {
        build: protocol::build_id().to_string(),
        you: AccountId(2),
        creator: ACCOUNT_1,
        assigned: Assignment::all_to(alex.account, [InvestigatorId(1)]),
        online: BTreeSet::from([alex.account]),
        members: vec![alex],
        prompt: LogPosition(0),
        state: Box::new(sample_state()),
        outcome: EngineOutcome::Done,
        log: Vec::new(),
        campaign: a_campaign(),
    };
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &serde_json::to_string(&hello).expect("a Hello serializes"),
    );
    let holders: Vec<String> = s
        .start_strip
        .expect("a campaign page's Hello shows the strip")
        .into_iter()
        .map(|entry| entry.member)
        .collect();
    assert_eq!(holders, ["Alex"]);
}

#[test]
fn a_mismatch_leaves_the_screen_it_covers() {
    let mut s = dropped_in_the_lobby();
    receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(&another_build(), Vec::new()),
    );
    assert_eq!(s.screen, Screen::Lobby);
    assert_eq!(s.status, ConnStatus::VersionMismatch);
    assert!(s.locks(Screen::Lobby), "nothing behind the overlay is live");
}

#[test]
fn a_hello_from_another_build_is_a_version_mismatch_that_reduces_nothing() {
    let mut s = ClientState::default();
    let received = receive(
        &mut s,
        &cards::TEST_REGISTRY,
        &hello_frame(
            &another_build(),
            vec![LogBatch::start(vec![Event::ScenarioStarted])],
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

/// [`sample_state`], ended at Resolution 1.
fn ended_state() -> GameState {
    let mut state = sample_state();
    state.ending = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    state
}

/// The frame of the `Applied` answering the prompt at log position 0, leaving
/// `state` and `outcome`.
fn applied_leaving(state: GameState, outcome: EngineOutcome) -> String {
    serde_json::to_string(&ServerMessage::Applied(Applied {
        state: Box::new(state),
        outcome,
        ..applied(1, Answered::Confirm)
    }))
    .expect("an Applied serializes")
}

/// Fold `frame` into `s`, which must read as one from this build.
pub(super) fn arrives(s: &mut ClientState, frame: &str) {
    assert_ne!(
        receive(s, &cards::TEST_REGISTRY, frame),
        Received::VersionMismatch
    );
}

/// A client on the board of a game being played, whose last answer has just
/// finished it.
fn just_finished() -> ClientState {
    let mut s = ClientState::default();
    arrives(&mut s, &hello_frame(protocol::build_id(), Vec::new()));
    arrives(&mut s, &applied_leaving(ended_state(), EngineOutcome::Done));
    s
}

/// The [`page_frame`] with its page naming `scenario` as the next.
fn page_naming(scenario: &str) -> String {
    let frame = page_frame(protocol::build_id(), false);
    let ServerMessage::CampaignPage {
        build,
        you,
        mut view,
        joined,
    } = serde_json::from_str(&frame).expect("the frame parses")
    else {
        panic!("a CampaignPage");
    };
    view.ahead = Ahead::Next(NextScenario {
        scenario: ScenarioId::new(scenario),
        built: true,
    });
    serde_json::to_string(&ServerMessage::CampaignPage {
        build,
        you,
        view,
        joined,
    })
    .expect("a CampaignPage serializes")
}

/// The scenario the page `s` holds names as the next.
fn page_names(s: &ClientState) -> Option<&str> {
    s.campaign_page
        .as_ref()?
        .next()
        .map(|next| next.scenario.as_str())
}

#[test]
fn a_page_over_a_finished_board_is_held_and_kept_up_to_date_behind_it() {
    let mut s = just_finished();

    for next in ["the-midnight-masks", "the-devourer-below"] {
        arrives(&mut s, &page_naming(next));
        assert_eq!(s.screen, Screen::Board);
        assert!(!s.locks(Screen::Board));
        assert_eq!(page_names(&s), Some(next));
    }

    assert!(s.continue_to_page());
    assert_eq!(s.screen, Screen::CampaignPage);
    assert_eq!(page_names(&s), Some("the-devourer-below"));
    // The board is left for good: a later page keeps the campaign page up.
    arrives(&mut s, &page_naming("the-midnight-masks"));
    assert_eq!(s.screen, Screen::CampaignPage);
}

#[test]
fn a_page_opening_a_new_connection_leaves_the_finished_board_up_and_connected() {
    let mut s = just_finished();
    s.status = s.status.retrying_after(SocketEnding::Disconnected);
    assert!(s.resolution_open, "a dropped connection leaves it open");

    arrives(&mut s, &page_naming("the-midnight-masks"));

    assert_eq!(s.screen, Screen::Board);
    assert_eq!(s.status, ConnStatus::Connected);
    assert!(s.resolution_open);
    assert_eq!(page_names(&s), Some("the-midnight-masks"));
}

#[test]
fn a_page_over_an_unfinished_game_takes_the_screen() {
    let mut s = ClientState::default();
    arrives(&mut s, &hello_frame(protocol::build_id(), Vec::new()));
    // Its ending is reached, and still resolving.
    let request = InputRequest::confirm("Continue");
    arrives(
        &mut s,
        &applied_leaving(ended_state(), test_support::awaiting_request(request)),
    );

    arrives(&mut s, &page_naming("the-midnight-masks"));

    assert_eq!(s.screen, Screen::CampaignPage);
}

/// The game was abandoned while this client's copy of the introduction was open.
#[test]
fn a_page_that_replaces_the_board_closes_the_introduction() {
    let mut s = ClientState::default();
    arrives(&mut s, &hello_frame(protocol::build_id(), Vec::new()));
    s.introduction.open = true;

    arrives(&mut s, &page_naming("the-gathering"));

    assert!(!s.introduction.open);
}

#[test]
fn a_new_games_hello_replaces_the_finished_board_its_resolution_and_the_held_page() {
    let mut s = just_finished();
    arrives(&mut s, &page_naming("the-midnight-masks"));

    arrives(&mut s, &hello_frame(protocol::build_id(), Vec::new()));

    assert_eq!(s.screen, Screen::Board);
    assert_eq!(s.finished_on_the_board(), None);
    assert!(!s.resolution_open);
    assert_eq!(s.campaign_page, None);
}

#[test]
fn the_resolution_opens_on_the_answer_that_finishes_the_game_and_not_before_or_on_a_hello() {
    let mut s = ClientState::default();
    arrives(&mut s, &hello_frame(protocol::build_id(), Vec::new()));
    let request = InputRequest::confirm("Continue");
    arrives(
        &mut s,
        &applied_leaving(ended_state(), test_support::awaiting_request(request)),
    );
    assert!(!s.resolution_open, "the ending is still resolving");

    assert!(just_finished().resolution_open);

    let mut opened = ClientState::default();
    let hello = hello_frame_of(protocol::build_id(), ended_state(), Vec::new());
    arrives(&mut opened, &hello);
    assert!(opened.finished_on_the_board().is_some());
    assert!(!opened.resolution_open);
}

/// The server keeps the finished game while its campaign page can't be read,
/// so a reconnect is sent that game again.
#[test]
fn a_reconnect_to_the_same_finished_game_leaves_the_resolution_open() {
    let mut s = just_finished();
    let hello = hello_frame_of(protocol::build_id(), ended_state(), Vec::new());
    arrives(&mut s, &hello);
    assert!(s.resolution_open);
}

#[test]
fn with_no_page_held_there_is_none_to_continue_to() {
    let mut s = just_finished();
    assert!(!s.continue_to_page());
    assert_eq!(s.screen, Screen::Board);
}
