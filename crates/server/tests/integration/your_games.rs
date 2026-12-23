//! `GET /campaigns`: the "Your campaigns" listing of every campaign the
//! signed-in account is a member of, over real HTTP with two accounts.

use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, lita_chantler, roland_banks, wendy_adams};
use game_core::action::{InputResponse, PlayerAction};
use game_core::scenario::ScenarioId;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{Difficulty, InvestigatorFate, Phase};
use game_core::test_support;
use protocol::live::LiveSummary;
use protocol::waiting::{Need, WaitsOn};
use protocol::{
    AccountId, CampaignEntry, CampaignEntryState, CampaignId, ClientMessage, EntryInvestigator,
    HowItEnded, LogPosition, ReplayCause, ServerMessage, UnresumableCause, UnresumableSummary,
};
use reqwest::StatusCode;
use scenarios::night_of_the_zealot;
use scenarios::the_gathering::ID as GATHERING;
use serde_json::json;
use sqlx::SqlitePool;

use crate::common::finishing::{
    self, FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID, FOLLOWING_SCENARIO_ID, KILLING_CAMPAIGN,
};
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT, TEST_CAMPAIGN, TEST_SCENARIO_ID};
use crate::lobby::{self, TwoMembers};
use crate::scenario_result;

/// `GET /campaigns` at `addr` with `cookie`, if there is one.
async fn get_campaigns(addr: SocketAddr, cookie: Option<&str>) -> reqwest::Response {
    common::send_with_cookie(
        common::http().get(format!("http://{addr}/campaigns")),
        cookie,
    )
    .await
}

/// The listing `GET /campaigns` returns to the account named `name`.
pub(crate) async fn listing_for(addr: SocketAddr, name: &str) -> Vec<CampaignEntry> {
    let cookie = common::sign_in_over_http(addr, name).await;
    let response = get_campaigns(addr, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.text().await.expect("a body");
    serde_json::from_str(&body).expect("a listing")
}

/// Now, in unix millis.
fn now_millis() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch");
    i64::try_from(since.as_millis()).expect("in range")
}

/// An entry's investigators as `(card code, holder, lead)`, in seating order.
fn investigators(entry: &CampaignEntry) -> Vec<(CardCode, AccountId, bool)> {
    entry
        .investigators
        .iter()
        .map(|i| (i.investigator.clone(), i.holder, i.lead))
        .collect()
}

#[tokio::test]
async fn a_member_sees_the_lobby_with_its_picks_and_never_a_campaign_it_is_not_a_member_of() {
    let before = now_millis();
    let mut members = lobby::tal_and_sam().await;
    lobby::pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    lobby::pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    let after = now_millis();
    // A second lobby of Tal's, whose link Sam never opens.
    let tal_only = lobby::create_lobby(members.addr, TEST_ACCOUNT).await;

    let listing = listing_for(members.addr, OTHER_ACCOUNT).await;

    let [entry] = listing.as_slice() else {
        panic!("Sam is a member of one game: {listing:?}");
    };
    assert_eq!(
        entry.campaign_id,
        CampaignId::new(members.campaign_id.as_str())
    );
    assert_eq!(entry.campaign, TEST_CAMPAIGN.id);
    assert_eq!(entry.difficulty, Some(Difficulty::Standard));
    assert_eq!(entry.creator, members.tal);
    assert_eq!(
        entry.state,
        CampaignEntryState::Lobby(WaitsOn::You(vec![Need::NotReady(daisy_walker::CODE)]))
    );
    assert_eq!(
        investigators(entry),
        [
            (daisy_walker::CODE, members.sam, false),
            (roland_banks::CODE, members.tal, false)
        ],
        "the picks in the order made, none leading before Begin campaign"
    );
    assert_eq!(entry.name(members.tal), Some(TEST_ACCOUNT));
    assert_eq!(entry.name(members.sam), Some(OTHER_ACCOUNT));
    assert!(
        (before..=after).contains(&entry.last_activity),
        "a lobby's last activity is when it was created: {}",
        entry.last_activity
    );

    let tal_listing = listing_for(members.addr, TEST_ACCOUNT).await;
    let mut tal_games: Vec<&str> = tal_listing.iter().map(|e| e.campaign_id.as_str()).collect();
    tal_games.sort_unstable();
    let mut expected = [members.campaign_id.as_str(), tal_only.as_str()];
    expected.sort_unstable();
    assert_eq!(tal_games, expected, "Tal is a member of both");
}

#[tokio::test]
async fn a_signed_out_request_is_refused() {
    let pool = common::memory_pool().await;
    let addr = common::spawn_server(pool).await;
    lobby::create_lobby(addr, TEST_ACCOUNT).await;

    let response = get_campaigns(addr, None).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// The next frame on `ws`, which must be `kind`.
async fn expect_frame(ws: &mut Client, kind: &str) {
    let frame = common::recv_within(ws).await;
    let seen = match &frame {
        ServerMessage::Hello { .. } => "Hello",
        ServerMessage::Applied(_) => "Applied",
        _ => "another frame",
    };
    assert_eq!(seen, kind, "{frame:?}");
}

/// The scenario an entry's game plays, and its summary.
fn playing(entry: &CampaignEntry) -> (&str, &LiveSummary) {
    let CampaignEntryState::Playing { scenario, summary } = &entry.state else {
        panic!("expected a game being played, got {:?}", entry.state);
    };
    (scenario.as_str(), summary)
}

/// Tal and Sam start The Gathering with Sam's Daisy leading, so the mulligan
/// asks Daisy first, then Tal's Roland once Sam keeps Daisy's hand.
#[tokio::test]
async fn a_started_game_is_live_with_who_it_waits_on_and_its_last_activity() {
    let mut members = lobby::tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    lobby::daisy_roland_agnes(&mut members).await;
    lobby::begin_seen_by_both(&mut members).await;
    let before_start = now_millis();
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    expect_frame(&mut members.tal_ws, "Hello").await;
    expect_frame(&mut members.sam_ws, "Hello").await;
    let after_start = now_millis();

    let listing = listing_for(members.addr, OTHER_ACCOUNT).await;

    let [entry] = listing.as_slice() else {
        panic!("Sam is a member of one game: {listing:?}");
    };
    assert_eq!(
        entry.campaign_id,
        CampaignId::new(members.campaign_id.as_str())
    );
    assert_eq!(entry.campaign, night_of_the_zealot::CAMPAIGN.id);
    assert_eq!(entry.creator, members.tal);
    assert_eq!(
        investigators(entry),
        [
            (daisy_walker::CODE, members.sam, true),
            (roland_banks::CODE, members.tal, false),
            (agnes_baker::CODE, members.tal, false)
        ],
        "the seated investigators in seating order, Daisy leading"
    );
    assert_eq!(entry.name(members.tal), Some(TEST_ACCOUNT));
    assert_eq!(entry.name(members.sam), Some(OTHER_ACCOUNT));
    let (scenario, sams) = playing(entry);
    assert_eq!(scenario, GATHERING);
    assert_eq!(
        sams.waits_on,
        WaitsOn::You(vec![Need::Prompt(daisy_walker::CODE)]),
        "the mulligan asks Sam's Daisy"
    );
    assert_eq!((sams.round, sams.phase), (1, Phase::Investigation));
    assert!(
        (before_start..=after_start).contains(&entry.last_activity),
        "with nothing logged, last activity is when the game started: {}",
        entry.last_activity
    );

    let before_answer = now_millis();
    common::send(
        &mut members.sam_ws,
        &ClientMessage::Submit {
            prompt: LogPosition(0),
            action: PlayerAction::ResolveInput {
                investigator: InvestigatorId(1),
                response: InputResponse::PickMultiple { selected: vec![] },
            },
        },
    )
    .await;
    expect_frame(&mut members.sam_ws, "Applied").await;
    expect_frame(&mut members.tal_ws, "Applied").await;
    let after_answer = now_millis();

    let listing = listing_for(members.addr, OTHER_ACCOUNT).await;

    let [entry] = listing.as_slice() else {
        panic!("Sam is a member of one game: {listing:?}");
    };
    assert_eq!(
        playing(entry).1.waits_on,
        WaitsOn::Others(vec![members.tal]),
        "the mulligan now asks Tal's Roland"
    );
    assert!(
        (before_answer..=after_answer).contains(&entry.last_activity),
        "last activity is when the last answer was logged: {}",
        entry.last_activity
    );
}

/// Make `account` a member of the campaign `campaign_id` in `pool`, as
/// opening its link does.
async fn add_member(pool: &SqlitePool, campaign_id: &str, account: AccountId) {
    sqlx::query("INSERT INTO campaign_members (campaign_id, account_id) VALUES (?, ?)")
        .bind(campaign_id)
        .bind(account.0)
        .execute(pool)
        .await
        .expect("add a member");
}

/// A game of the mock scenario the [`TEST_ACCOUNT`] created, holds and is a
/// member of, with its mulligan answered, stored by the build
/// `"older-build"`. Returns the id of the game's campaign.
pub(crate) async fn played_by_an_older_build(pool: &SqlitePool, game_id: &str) -> CampaignId {
    let tester = common::test_account(pool).await;
    let common::Started {
        campaign_id,
        mut session,
    } = common::create_game(pool, game_id).await;
    session
        .apply(
            tester,
            session.live().prompt(),
            PlayerAction::ResolveInput {
                investigator: InvestigatorId(1),
                response: InputResponse::PickMultiple { selected: vec![] },
            },
        )
        .await
        .expect("the mulligan is accepted");
    add_member(pool, campaign_id.as_str(), tester).await;
    sqlx::query("UPDATE games SET created_build = 'older-build' WHERE game_id = ?")
        .bind(game_id)
        .execute(pool)
        .await
        .expect("set the build it was created on");
    campaign_id
}

/// The game's logged mulligan is turned into a `Confirm`, which the engine
/// rejects for it, as a build whose engine changed would.
#[tokio::test]
async fn a_game_whose_log_no_longer_replays_is_listed_unresumable_with_where_it_stopped() {
    let pool = common::memory_pool().await;
    let before = now_millis();
    let campaign = played_by_an_older_build(&pool, "stale").await;
    let after = now_millis();
    let tester = common::test_account(&pool).await;
    common::set_logged(&pool, "stale", 0, "$.response", "Confirm").await;
    let addr = common::spawn_server(pool).await;

    let listing = listing_for(addr, TEST_ACCOUNT).await;

    let [entry] = listing.as_slice() else {
        panic!("the Tester is a member of one game: {listing:?}");
    };
    assert_eq!(entry.campaign_id, campaign);
    assert_eq!(entry.creator, tester);
    assert_eq!(
        investigators(entry),
        [(test_support::TEST_INV.into(), tester, true)]
    );
    assert_eq!(entry.name(tester), Some(TEST_ACCOUNT));
    assert!(
        (before..=after).contains(&entry.last_activity),
        "last activity is when the last answer was logged: {}",
        entry.last_activity
    );
    assert_eq!(
        entry.state,
        CampaignEntryState::Unresumable {
            scenario: Some(ScenarioId::new(TEST_SCENARIO_ID)),
            summary: UnresumableSummary {
                reason: UnresumableCause::Replay {
                    seq: 0,
                    cause: ReplayCause::Rejected,
                },
                logged_answers: 1,
                created_build: Some("older-build".to_owned()),
                server_build: protocol::build_id().to_owned(),
            },
        }
    );
}

/// The scenario of the one campaign listed to the [`TEST_ACCOUNT`] after its
/// game's stored format version became 99 and its creation inputs `inputs`,
/// still listed with the campaign's own investigator.
async fn scenario_listed_from_another_format(inputs: &str) -> Option<String> {
    let pool = common::memory_pool().await;
    played_by_an_older_build(&pool, "other-format").await;
    common::set_format_version(&pool, "other-format", 99).await;
    common::set_inputs(&pool, "other-format", inputs).await;
    let tester = common::test_account(&pool).await;
    let addr = common::spawn_server(pool).await;
    let entry = only_entry(addr, TEST_ACCOUNT).await;
    assert_eq!(
        investigators(&entry),
        [(test_support::TEST_INV.into(), tester, true)],
        "{inputs}"
    );
    let CampaignEntryState::Unresumable { scenario, summary } = entry.state else {
        panic!("expected an unresumable game, got {:?}", entry.state);
    };
    assert_eq!(summary.reason, UnresumableCause::Version);
    scenario.map(|scenario| scenario.as_str().to_owned())
}

/// Inputs that lack most fields and carry one this build doesn't know, but
/// still name the scenario. Their roster isn't read: the investigators are the
/// campaign's own.
#[tokio::test]
async fn a_game_of_another_format_is_listed_with_the_scenario_its_inputs_still_name() {
    let inputs = json!({
        "scenario_id": "a-later-scenario",
        "roster": [{"investigator": roland_banks::CODE}, {"investigator": daisy_walker::CODE}],
        "lead": 1,
        "later": true,
    });

    let scenario = scenario_listed_from_another_format(&inputs.to_string()).await;

    assert_eq!(scenario.as_deref(), Some("a-later-scenario"));
}

#[tokio::test]
async fn a_game_whose_inputs_say_nothing_is_still_listed_naming_no_scenario() {
    for inputs in ["not JSON", "[]", r#"{"scenario_id": 7, "roster": "none"}"#] {
        assert_eq!(
            scenario_listed_from_another_format(inputs).await,
            None,
            "{inputs}"
        );
    }
}

/// The one entry of the listing the account named `name` gets.
async fn only_entry(addr: SocketAddr, name: &str) -> CampaignEntry {
    let mut listing = listing_for(addr, name).await;
    assert_eq!(listing.len(), 1, "one campaign: {listing:?}");
    listing.remove(0)
}

/// What Tal's listing and then Sam's say the one campaign waits on.
async fn waits_on(members: &TwoMembers) -> [WaitsOn; 2] {
    let mut told = Vec::new();
    for name in [TEST_ACCOUNT, OTHER_ACCOUNT] {
        let entry = only_entry(members.addr, name).await;
        told.push(
            entry
                .state
                .waits_on()
                .unwrap_or_else(|| panic!("it waits on someone: {:?}", entry.state))
                .clone(),
        );
    }
    told.try_into().expect("two accounts")
}

/// Sam marks Daisy ready, so only Tal's Roland isn't, in the lobby and after
/// the scenario that took both marks back.
#[tokio::test]
async fn a_campaign_with_only_tals_investigator_unready_needs_tal_and_not_sam() {
    let tals = |members: &TwoMembers| {
        [
            WaitsOn::You(vec![Need::NotReady(roland_banks::CODE)]),
            WaitsOn::Others(vec![members.tal]),
        ]
    };
    let mut members =
        lobby::tal_and_sam_at(finishing::finishing_registries(), &FINISHING_CAMPAIGN).await;
    lobby::pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    lobby::pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    lobby::set_ready(&mut members.sam_ws, &daisy_walker::CODE, true).await;
    let _ = lobby::recv_lobby(&mut members.sam_ws).await;
    let _ = lobby::recv_lobby(&mut members.tal_ws).await;
    assert_eq!(waits_on(&members).await, tals(&members), "in the lobby");

    lobby::begin_seen_by_both(&mut members).await;
    let _ = scenario_result::finish(&mut members).await;
    lobby::decline_every_offer(&mut members).await;
    lobby::page_seen_by_both(&mut members, false, async |ws| {
        lobby::set_ready(ws, &daisy_walker::CODE, true).await;
    })
    .await;
    assert_eq!(
        waits_on(&members).await,
        tals(&members),
        "between scenarios"
    );
}

/// The killing scenario ends in the shape of The Gathering's Resolution 3:
/// everyone who played is killed and Lita is offered to nobody.
#[tokio::test]
async fn an_offer_naming_nobody_needs_the_creator_only_once_an_investigator_is_added() {
    let mut members = scenario_result::begun_of(&KILLING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    assert_eq!(
        waits_on(&members).await,
        [WaitsOn::Investigator, WaitsOn::Investigator]
    );
    let entry = only_entry(members.addr, OTHER_ACCOUNT).await;
    assert!(
        entry
            .investigators
            .iter()
            .all(|seated| seated.fate == Some(InvestigatorFate::Killed)),
        "both are listed killed: {:?}",
        entry.investigators
    );

    lobby::sam_adds_wendy(&mut members).await;

    assert_eq!(
        waits_on(&members).await,
        [
            WaitsOn::You(vec![Need::ChooseWhoEarns(lita_chantler::CODE)]),
            WaitsOn::You(vec![Need::NotReady(wendy_adams::CODE)]),
        ]
    );
}

/// Each campaign is backdated, so its creation can't be mistaken for what
/// happened in it since.
#[tokio::test]
async fn last_activity_is_the_finish_then_end_campaign_and_never_the_creation() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    sqlx::query("UPDATE campaigns SET created_at = 1000")
        .execute(&members.pool)
        .await
        .expect("backdate the campaign");
    let listed =
        async |members: &TwoMembers| only_entry(members.addr, OTHER_ACCOUNT).await.last_activity;
    assert_eq!(listed(&members).await, 1000, "nothing has happened in it");

    let _ = scenario_result::finish(&mut members).await;
    let (finished_at,): (i64,) = sqlx::query_as("SELECT finished_at FROM scenario_results")
        .fetch_one(&members.pool)
        .await
        .expect("one result");
    assert_eq!(listed(&members).await, finished_at);

    lobby::decline_every_offer(&mut members).await;
    lobby::ready_everyone(&mut members).await;
    assert_eq!(
        listed(&members).await,
        finished_at,
        "an answered offer and a ready mark aren't play"
    );

    let before = now_millis();
    common::send(&mut members.tal_ws, &ClientMessage::EndCampaign).await;
    let _ = lobby::recv_page(&mut members.tal_ws).await;
    let ended = listed(&members).await;
    assert!(
        (before..=now_millis()).contains(&ended) && ended >= finished_at,
        "End campaign is the last thing that happened: {ended}"
    );
}

/// Sam's Daisy sits the following scenario out, and Tal's Roland plays it
/// alone.
#[tokio::test]
async fn an_investigator_sitting_out_stays_listed_while_the_others_play() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    lobby::page_seen_by_both(&mut members, false, async |ws| {
        lobby::sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    lobby::decline_every_offer(&mut members).await;
    let _ = scenario_result::start(&mut members).await;

    let entry = only_entry(members.addr, OTHER_ACCOUNT).await;

    assert_eq!(playing(&entry).0, FOLLOWING_SCENARIO_ID);
    let alive = Some(InvestigatorFate::Alive);
    assert_eq!(
        entry.investigators,
        [
            EntryInvestigator {
                investigator: roland_banks::CODE,
                holder: members.tal,
                lead: true,
                sitting_out: false,
                fate: alive,
            },
            EntryInvestigator {
                investigator: daisy_walker::CODE,
                holder: members.sam,
                lead: false,
                sitting_out: true,
                fate: alive,
            },
        ]
    );
}

/// The rows show no deck, so one that doesn't read hides neither the campaign
/// being played nor the account's others.
#[tokio::test]
async fn a_deck_that_no_longer_reads_doesnt_hide_a_campaign_being_played() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::start(&mut members).await;
    sqlx::query("UPDATE campaign_investigators SET decklist = 'not JSON'")
        .execute(&members.pool)
        .await
        .expect("break the stored decks");

    let entry = only_entry(members.addr, OTHER_ACCOUNT).await;

    assert_eq!(playing(&entry).0, FINISHING_SCENARIO_ID);
    assert_eq!(
        investigators(&entry),
        [
            (roland_banks::CODE, members.tal, true),
            (daisy_walker::CODE, members.sam, false),
        ]
    );
}

/// Nothing a deploy changes moves a campaign its players ended: neither its
/// finished game's format nor its record's, which only leaves its difficulty
/// and its investigators' fates out.
#[tokio::test]
async fn an_ended_campaign_is_listed_finished_whatever_no_longer_reads() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::EndCampaign).await;
    let _ = lobby::recv_page(&mut members.tal_ws).await;
    let ended = CampaignEntryState::Ended {
        after: Some(ScenarioId::new(FINISHING_SCENARIO_ID)),
        how: HowItEnded::ByThePlayers,
    };
    let game_id = scenario_result::last_game(&members.pool, &members.campaign_id).await;

    common::set_format_version(&members.pool, &game_id, 99).await;
    let entry = only_entry(members.addr, OTHER_ACCOUNT).await;
    assert_eq!(entry.state, ended);
    assert_eq!(entry.difficulty, Some(Difficulty::Standard));

    lobby::store_record_json(&members.pool, &members.campaign_id, "not JSON").await;
    let entry = only_entry(members.addr, OTHER_ACCOUNT).await;
    assert_eq!(entry.state, ended);
    assert_eq!(entry.difficulty, None);
    assert_eq!(entry.investigators.len(), 2);
    assert!(entry
        .investigators
        .iter()
        .all(|seated| seated.fate.is_none()));
}
