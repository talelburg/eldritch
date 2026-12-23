//! The "Your campaigns" page at `/`: the listing `GET /campaigns` returned,
//! set in the store, rendered in its groups, newest first, with New campaign
//! in the page's heading.
//!
//! wasm32-only.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::{Difficulty, InvestigatorFate, Phase};
use leptos::prelude::Update as _;
use leptos::task;
use protocol::live::LiveSummary;
use protocol::lobby::Member;
use protocol::waiting::{Need, WaitsOn};
use protocol::{
    AccountId, CampaignEntry, CampaignEntryState, CampaignId, CampaignReading, EntryInvestigator,
    HowItEnded, SignedIn, UnresumableCause, UnresumableSummary,
};
use wasm_bindgen::JsCast as _;
use web::socket_ending::{NextStep, SocketEnding};
use web::store::{ClientState, DeleteAnswer, Screen};
use web::url;
use web_sys::Element;

use crate::common::{self, BoardHandle};
use crate::lobby::click;
use crate::more_menu::{choose, open_menu};

/// Tal, who creates the games.
const TAL: AccountId = AccountId(1);
/// Sam, signed in and looking at the page.
const SAM: AccountId = AccountId(2);
/// Alex, another member.
const ALEX: AccountId = AccountId(3);
/// Daisy Walker 01002.
const DAISY: &str = "01002";
/// Roland Banks 01001.
const ROLAND: &str = "01001";
/// Agnes Baker 01004.
const AGNES: &str = "01004";
/// Wendy Adams 01005.
const WENDY: &str = "01005";
/// Lita Chantler 01117.
const LITA: &str = "01117";

/// Night of the Zealot at Standard, created by Tal, with Sam's Daisy leading and
/// Tal's Roland, last played at `at` and standing at `state`.
fn campaign(campaign_id: &str, at: i64, state: CampaignEntryState) -> CampaignEntry {
    CampaignEntry {
        campaign_id: CampaignId::new(campaign_id),
        campaign: "night-of-the-zealot".to_string(),
        difficulty: Some(Difficulty::Standard),
        creator: TAL,
        investigators: vec![
            EntryInvestigator {
                lead: true,
                ..investigator(DAISY, SAM)
            },
            investigator(ROLAND, TAL),
        ],
        names: [(TAL, "Tal"), (SAM, "Sam"), (ALEX, "Alex")]
            .map(|(account, name)| Member {
                account,
                display_name: name.to_string(),
            })
            .to_vec(),
        last_activity: at,
        state,
    }
}

/// The investigator `code`, held by `holder`, alive and playing.
fn investigator(code: &str, holder: AccountId) -> EntryInvestigator {
    EntryInvestigator {
        investigator: CardCode::new(code),
        holder,
        lead: false,
        sitting_out: false,
        fate: Some(InvestigatorFate::Alive),
    }
}

fn the_gathering() -> ScenarioId {
    ScenarioId::new("the-gathering")
}

/// In its lobby, waiting on `waits_on`.
fn lobby(campaign_id: &str, at: i64, waits_on: WaitsOn) -> CampaignEntry {
    campaign(campaign_id, at, CampaignEntryState::Lobby(waits_on))
}

/// Before The Midnight Masks, waiting on `waits_on`.
fn between_scenarios(campaign_id: &str, at: i64, waits_on: WaitsOn) -> CampaignEntry {
    let next = ScenarioId::new("the-midnight-masks");
    campaign(
        campaign_id,
        at,
        CampaignEntryState::BetweenScenarios { next, waits_on },
    )
}

/// In round 3's Investigation phase of The Gathering, waiting on `waits_on`.
fn playing(campaign_id: &str, at: i64, waits_on: WaitsOn) -> CampaignEntry {
    let state = CampaignEntryState::Playing {
        scenario: the_gathering(),
        summary: LiveSummary {
            round: 3,
            phase: Phase::Investigation,
            waits_on,
        },
    };
    campaign(campaign_id, at, state)
}

/// Ended `how`, after The Gathering.
fn ended(campaign_id: &str, at: i64, how: HowItEnded) -> CampaignEntry {
    let after = Some(the_gathering());
    campaign(campaign_id, at, CampaignEntryState::Ended { after, how })
}

/// Waiting for Tal alone.
fn for_tal() -> WaitsOn {
    WaitsOn::Others(vec![TAL])
}

/// Waiting for the reader's Daisy to answer a prompt.
fn for_daisy() -> WaitsOn {
    WaitsOn::You(vec![Need::Prompt(CardCode::new(DAISY))])
}

/// Mount the page at `Home` with `listing` in the store.
async fn mount_page(listing: Option<Vec<CampaignEntry>>) -> BoardHandle {
    let client = ClientState {
        screen: Screen::Home,
        campaigns: listing,
        ..ClientState::default()
    };
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;
    handle
}

/// [`mount_page`], signed in as `account`.
async fn mount_page_as(account: AccountId, listing: Vec<CampaignEntry>) -> BoardHandle {
    let client = ClientState {
        screen: Screen::Home,
        campaigns: Some(listing),
        account: Some(SignedIn {
            account_id: account,
            display_name: "Tal".to_string(),
        }),
        ..ClientState::default()
    };
    let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
    task::tick().await;
    handle
}

/// The text of every `sel` under `handle`'s root, in document order.
fn texts(handle: &BoardHandle, sel: &str) -> Vec<String> {
    common::texts_in(&handle.root, sel)
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn new_campaign_sits_in_the_heading_and_an_empty_listing_shows_no_group() {
    let handle = mount_page(Some(vec![])).await;

    assert_eq!(
        texts(&handle, ".home .games-heading h1"),
        ["Your campaigns"]
    );
    assert_eq!(
        texts(&handle, ".home .games-heading .home-new-game"),
        ["New campaign"]
    );
    assert!(texts(&handle, ".games-group").is_empty(), "no empty group");
}

/// The campaigns listed, by id, in the order the page shows them.
fn listed(handle: &BoardHandle) -> Vec<String> {
    let rows = handle
        .root
        .query_selector_all(".game-row-item")
        .expect("query");
    (0..rows.length())
        .filter_map(|i| rows.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .filter_map(|item| item.get_attribute("data-game"))
        .collect()
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn campaigns_are_listed_in_three_groups_newest_first_with_those_that_need_you_on_top() {
    let handle = mount_page(Some(vec![
        stale("c-stale", 9_000, UnresumableCause::Version),
        ended("c-ended", 7_000, HowItEnded::ByThePlayers),
        playing("c-tals", 6_000, for_tal()),
        playing("c-mine", 1_000, for_daisy()),
        ended("c-lost", 8_000, HowItEnded::NobodyCanPlay),
        lobby("c-lobby", 5_000, WaitsOn::Investigator),
        between_scenarios(
            "c-ready",
            2_000,
            WaitsOn::You(vec![Need::NotReady(CardCode::new(DAISY))]),
        ),
    ]))
    .await;

    assert_eq!(
        texts(&handle, ".games-group-title"),
        ["In progress", "Finished", "Can't resume"]
    );
    assert_eq!(
        listed(&handle),
        ["c-ready", "c-mine", "c-tals", "c-lobby", "c-lost", "c-ended", "c-stale"]
    );
    assert_eq!(
        texts(&handle, ".game-row.needs-you .row-pill"),
        ["Daisy Walker isn't ready", "Daisy Walker needs you"],
        "only the rows that need the reader are highlighted"
    );
    assert_eq!(texts(&handle, ".game-row.needs-you").len(), 2);
    assert_eq!(
        handle
            .root
            .query_selector_all(r#".game-row[href="/campaigns/c-tals"]"#)
            .expect("query")
            .length(),
        1,
        "a row opens its campaign's link"
    );
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_group_with_no_campaign_is_left_out() {
    let handle = mount_page(Some(vec![ended(
        "c-lost",
        1_000,
        HowItEnded::NobodyCanPlay,
    )]))
    .await;

    assert_eq!(texts(&handle, ".games-group-title"), ["Finished"]);
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_row_is_titled_with_its_campaign_and_says_where_it_stands() {
    let mut never_finished_one = ended("c-6", 1_000, HowItEnded::ByThePlayers);
    never_finished_one.state = CampaignEntryState::Ended {
        after: None,
        how: HowItEnded::ByThePlayers,
    };
    let handle = mount_page(Some(vec![
        lobby("c-1", 6_000, for_tal()),
        between_scenarios("c-2", 5_000, for_tal()),
        playing("c-3", 4_000, for_tal()),
        ended("c-4", 3_000, HowItEnded::NobodyCanPlay),
        never_finished_one,
        stale("c-7", 1_000, UnresumableCause::Version),
    ]))
    .await;

    assert_eq!(
        texts(&handle, ".row-title"),
        ["Night of the Zealot · Standard"; 6]
    );
    assert_eq!(
        texts(&handle, ".row-place"),
        [
            "In the lobby",
            "Between scenarios · The Midnight Masks is next",
            "The Gathering · Round 3 · Investigation",
            "Stopped after The Gathering",
            "No scenario finished",
            "The Gathering",
        ]
    );
}

/// An unknown campaign shows its id, and a record this build can't read leaves
/// the difficulty and the fates out.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn what_this_build_cant_read_is_left_out_of_the_row() {
    let mut unreadable = stale("c-stale", 1_000, UnresumableCause::Version);
    unreadable.campaign = "a-later-campaign".to_string();
    unreadable.difficulty = None;
    for seated in &mut unreadable.investigators {
        seated.fate = None;
    }
    if let CampaignEntryState::Unresumable { scenario, .. } = &mut unreadable.state {
        *scenario = None;
    }
    let handle = mount_page_as(TAL, vec![unreadable]).await;

    assert_eq!(texts(&handle, ".row-title"), ["a-later-campaign"]);
    assert!(texts(&handle, ".row-place").is_empty());
    assert_eq!(texts(&handle, ".row-status"), ["Can't be resumed"]);
    assert_eq!(texts(&handle, ".row-investigator").len(), 2);
    assert_eq!(rows_with_a_menu(&handle), ["c-stale"], "still deletable");
}

/// One pill for each thing the reader can do, and nobody else is named beside
/// them.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_row_that_needs_you_has_a_pill_for_each_thing_you_can_do() {
    let (daisy, roland, lita) = (
        CardCode::new(DAISY),
        CardCode::new(ROLAND),
        CardCode::new(LITA),
    );
    for (needs, pills) in [
        (
            vec![Need::Prompt(daisy.clone()), Need::Prompt(roland.clone())],
            vec!["Daisy Walker needs you", "Roland Banks needs you"],
        ),
        (
            vec![
                Need::NotReady(daisy),
                Need::Offer {
                    card: lita.clone(),
                    investigator: roland,
                },
            ],
            vec![
                "Daisy Walker isn't ready",
                "Lita Chantler is offered to Roland Banks",
            ],
        ),
        (
            vec![Need::ChooseWhoEarns(lita)],
            vec!["Choose who earns Lita Chantler"],
        ),
        (vec![Need::Begin], vec!["Ready to begin"]),
        (vec![Need::Start], vec!["Ready to start"]),
    ] {
        let handle = mount_page(Some(vec![between_scenarios(
            "c-1",
            1_000,
            WaitsOn::You(needs),
        )]))
        .await;

        assert_eq!(texts(&handle, ".row-pill"), pills);
        assert!(texts(&handle, ".row-status").is_empty(), "{pills:?}");
    }
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_row_that_doesnt_need_you_says_whom_or_what_it_waits_for() {
    for (waits_on, says) in [
        (WaitsOn::Others(vec![TAL]), "Waiting for Tal"),
        (WaitsOn::Others(vec![TAL, ALEX]), "Waiting for Tal and Alex"),
        (
            WaitsOn::Others(vec![AccountId(9)]),
            "Waiting for a holder who has left",
        ),
        (WaitsOn::CreatorToBegin, "Waiting for Tal to begin"),
        (WaitsOn::CreatorToStart, "Waiting for Tal to start"),
        (WaitsOn::Investigator, "Waiting for an investigator to join"),
        (WaitsOn::NextScenario, "The Midnight Masks isn't built yet"),
    ] {
        let handle = mount_page(Some(vec![between_scenarios("c-1", 1_000, waits_on)])).await;

        assert_eq!(texts(&handle, ".row-status"), [says]);
        assert!(texts(&handle, ".row-pill").is_empty(), "{says}");
        assert!(texts(&handle, ".game-row.needs-you").is_empty(), "{says}");
    }
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_finished_row_says_how_it_ended_and_an_unresumable_one_only_that_it_cant_be() {
    let handle = mount_page(Some(vec![
        ended("c-1", 3_000, HowItEnded::ByThePlayers),
        ended("c-2", 2_000, HowItEnded::NobodyCanPlay),
        stale("c-3", 1_000, UnresumableCause::Fingerprint),
    ]))
    .await;

    assert_eq!(
        texts(&handle, ".row-status"),
        ["Ended by the players", "Lost", "Can't be resumed"]
    );
}

/// Daisy leads, Roland sits out, Agnes was killed and Wendy driven insane,
/// held by a member who has left.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_row_names_each_investigator_with_their_holder_and_whether_they_are_still_in_it() {
    let mut entry = between_scenarios("c-1", 1_000, for_tal());
    entry.investigators[1].sitting_out = true;
    entry.investigators.push(EntryInvestigator {
        fate: Some(InvestigatorFate::Killed),
        ..investigator(AGNES, ALEX)
    });
    entry.investigators.push(EntryInvestigator {
        fate: Some(InvestigatorFate::Insane),
        sitting_out: true,
        ..investigator(WENDY, AccountId(9))
    });
    let handle = mount_page(Some(vec![entry])).await;

    assert_eq!(
        texts(&handle, ".row-investigator"),
        [
            "Daisy Walker★Sam",
            "Roland BanksSitting outTal",
            "Agnes BakerKilledAlex",
            "Wendy AdamsDriven insaneholder has left",
        ]
    );
    assert_eq!(
        texts(&handle, ".row-investigator.sitting-out"),
        ["Roland BanksSitting outTal"],
        "one no longer alive is struck, not muted"
    );
    assert_eq!(
        texts(&handle, ".row-investigator s"),
        ["Agnes Baker", "Wendy Adams"]
    );
}

/// A game of The Gathering, last played at `at`, which this build can't replay for
/// `reason`, with 340 answers logged, created on build `"older-build"` and
/// listed by a server running `"newer-build"`.
pub(crate) fn stale(campaign_id: &str, at: i64, reason: UnresumableCause) -> CampaignEntry {
    let state = CampaignEntryState::Unresumable {
        scenario: Some(the_gathering()),
        summary: UnresumableSummary {
            reason,
            logged_answers: 340,
            created_build: Some("older-build".to_string()),
            server_build: "newer-build".to_string(),
        },
    };
    campaign(campaign_id, at, state)
}

/// One campaign of every kind Tal created, and a lobby Alex did.
fn tals_games_and_alexs_lobby() -> Vec<CampaignEntry> {
    let alexs = CampaignEntry {
        creator: ALEX,
        ..lobby("g-alex", 4_000, for_tal())
    };
    vec![
        lobby("g-lobby", 5_000, for_tal()),
        alexs,
        playing("g-live", 3_000, for_daisy()),
        ended("g-done", 2_000, HowItEnded::NobodyCanPlay),
        stale("g-stale", 1_000, UnresumableCause::Version),
    ]
}

/// The games whose row has a ⋯ menu, in document order.
fn rows_with_a_menu(handle: &BoardHandle) -> Vec<String> {
    let nodes = handle
        .root
        .query_selector_all(".game-row-item")
        .expect("query");
    (0..nodes.length())
        .filter_map(|i| nodes.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .filter(|item| {
            item.query_selector(".more-menu-toggle")
                .expect("query")
                .is_some()
        })
        .filter_map(|item| item.get_attribute("data-game"))
        .collect()
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn delete_is_on_every_kind_of_row_the_account_created_and_no_other() {
    let handle = mount_page_as(TAL, tals_games_and_alexs_lobby()).await;

    let mut with_a_menu = rows_with_a_menu(&handle);
    with_a_menu.sort();
    assert_eq!(with_a_menu, ["g-done", "g-live", "g-lobby", "g-stale"]);
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_member_who_created_none_of_the_campaigns_has_no_delete() {
    let handle = mount_page_as(SAM, tals_games_and_alexs_lobby()).await;

    assert!(rows_with_a_menu(&handle).is_empty());
}

/// The only way to delete a campaign this server can't read, whose link opens
/// nothing.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_rows_delete_asks_first_then_deletes_that_campaign() {
    let mut handle = mount_page_as(TAL, tals_games_and_alexs_lobby()).await;
    let row = r#".game-row-item[data-game="g-stale"]"#;

    assert_eq!(open_menu(&handle, row).await, ["Delete campaign"]);
    choose(&handle, row, "Delete campaign").await;

    assert_eq!(
        texts(&handle, ".confirm-dialog .confirm-question"),
        ["Delete for everyone? This can't be undone."]
    );
    assert!(handle.deleted.try_recv().is_err(), "nothing is deleted yet");

    click(&handle, ".confirm-dialog .confirm-delete");
    task::tick().await;

    assert_eq!(
        handle.deleted.try_recv().ok(),
        Some(CampaignId::new("g-stale"))
    );
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn home_after_a_no_longer_a_member_or_deleted_close_says_why_in_a_toast() {
    for (ending, toast) in [
        (
            SocketEnding::NoLongerMember,
            "You're no longer a member of this campaign",
        ),
        (SocketEnding::Deleted, "This campaign was deleted"),
    ] {
        // The address the close sends the client to, read back as the
        // transport reads it on arriving at the home page.
        let NextStep::GoHome(ended) = ending.next_step() else {
            panic!("the close goes home");
        };
        let address = url::home_path(ended);
        let query = &address[address.find('?').expect("the address names the ending")..];
        let client = ClientState {
            screen: Screen::Home,
            campaigns: Some(vec![]),
            toast: url::ended_from_query(query).map(|ended| ended.toast().to_string()),
            ..ClientState::default()
        };
        let handle = common::mount_board(client, cards::TEST_REGISTRIES).await;
        task::tick().await;

        assert_eq!(texts(&handle, ".toast"), [toast], "{ending:?}");
        assert_eq!(texts(&handle, ".home .games-heading").len(), 1, "on Home");
    }
}

/// Another tab deleted Tal's stale game first, so Tal's delete finds none.
#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_delete_the_server_finds_no_campaign_for_drops_the_row_and_says_so() {
    let handle = mount_page_as(TAL, tals_games_and_alexs_lobby()).await;

    handle
        .store
        .update(|s| s.delete_answered(&CampaignId::new("g-stale"), DeleteAnswer::NotFound));
    task::tick().await;

    assert!(!rows_with_a_menu(&handle).contains(&"g-stale".to_string()));
    assert_eq!(
        texts(&handle, ".toast"),
        ["This campaign was already deleted"]
    );
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn a_delete_that_failed_keeps_the_row_and_asks_for_a_retry() {
    let handle = mount_page_as(TAL, tals_games_and_alexs_lobby()).await;

    handle
        .store
        .update(|s| s.delete_answered(&CampaignId::new("g-stale"), DeleteAnswer::Failed));
    task::tick().await;

    assert!(rows_with_a_menu(&handle).contains(&"g-stale".to_string()));
    assert_eq!(
        texts(&handle, ".toast"),
        ["Couldn't delete the campaign, try again."]
    );
}

#[wasm_bindgen_test::wasm_bindgen_test]
async fn an_ended_campaigns_row_says_how_it_ended_and_how_much_was_played() {
    let sequence_over = |reading| HowItEnded::SequenceOver {
        reading,
        scenarios: 3,
    };
    let mut nothing_finished = ended("c-5", 1_000, HowItEnded::ByThePlayers);
    nothing_finished.state = CampaignEntryState::Ended {
        after: None,
        how: HowItEnded::ByThePlayers,
    };
    let handle = mount_page(Some(vec![
        ended("c-1", 5_000, sequence_over(CampaignReading::Won)),
        ended("c-2", 4_000, sequence_over(CampaignReading::Lost)),
        ended("c-3", 3_000, sequence_over(CampaignReading::Survived)),
        ended("c-4", 2_000, HowItEnded::NobodyCanPlay),
        nothing_finished,
    ]))
    .await;

    assert_eq!(texts(&handle, ".games-group-title"), ["Finished"]);
    assert_eq!(
        texts(&handle, ".row-status"),
        ["Won", "Lost", "Survived", "Lost", "Ended by the players"]
    );
    assert_eq!(
        texts(&handle, ".row-place"),
        [
            "All 3 scenarios played",
            "All 3 scenarios played",
            "All 3 scenarios played",
            "Stopped after The Gathering",
            "No scenario finished",
        ]
    );
}
