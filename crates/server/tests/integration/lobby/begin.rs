//! Begin campaign: the creator fixes the investigators, and every connected
//! member moves to the campaign page, which survives a restart and which
//! Start starts the next scenario from.

use std::net::SocketAddr;

use cards::impls::{agnes_baker, daisy_walker, roland_banks, wendy_adams};
use game_core::state::{CampaignRecord, ChaosBag, ChaosToken, Difficulty, InvestigatorRecord};
use protocol::lobby::LobbyRefusal;
use protocol::{
    CampaignEntryState, ClientMessage, ServerMessage, UnresumableCause, CLOSE_UNRESUMABLE,
};
use reqwest::StatusCode;
use sqlx::SqlitePool;

use super::{
    begin_seen_by_both, daisy_roland_agnes, delete::delete_as, no_random_weakness,
    random_weakness_seen_by_both, recv_page, recv_refusal, seating, set_lead, take, tal_and_sam,
    tal_and_sam_at_the_gathering, JO,
};
use crate::common::{self, OTHER_ACCOUNT, TEST_ACCOUNT, TEST_SCENARIO_ID};
use crate::your_games;

#[tokio::test]
async fn begin_campaign_moves_every_member_to_the_campaign_page_seated_in_the_order_taken() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;

    for (ws, account) in [
        (&mut members.tal_ws, members.tal),
        (&mut members.sam_ws, members.sam),
    ] {
        let (you, view, joined) = recv_page(ws).await;
        assert_eq!(you, account, "each connection is sent its own page");
        assert!(!joined);
        assert_eq!(
            view.scenario_id.as_str(),
            TEST_SCENARIO_ID,
            "the next scenario"
        );
        assert_eq!(
            seating(&view),
            [
                (daisy_walker::CODE, members.sam),
                (roland_banks::CODE, members.tal),
                (agnes_baker::CODE, members.tal)
            ]
        );
        assert_eq!(view.lead, daisy_walker::CODE, "the first taken leads");
    }
}

#[tokio::test]
async fn only_the_creator_may_begin_and_only_once_somebody_has_an_investigator() {
    let mut members = tal_and_sam().await;

    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;
    assert_eq!(
        recv_refusal(&mut members.tal_ws).await,
        LobbyRefusal::NoPicks
    );

    daisy_roland_agnes(&mut members).await;
    common::send(&mut members.sam_ws, &ClientMessage::BeginCampaign).await;
    assert_eq!(
        recv_refusal(&mut members.sam_ws).await,
        LobbyRefusal::NotCreator
    );
    // Still a lobby: a Take is applied.
    take(&mut members.sam_ws, &wendy_adams::CODE).await;
    assert!(matches!(
        common::recv_within(&mut members.sam_ws).await,
        ServerMessage::Lobby { .. }
    ));
}

#[tokio::test]
async fn opening_the_link_between_begin_and_start_makes_a_member_without_an_investigator() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    let before = begin_seen_by_both(&mut members).await;
    common::add_account(&members.pool, JO).await;

    let mut jo_ws = common::connect_as(members.addr, &members.campaign_id, JO).await;

    let (_, view, joined) = recv_page(&mut jo_ws).await;
    assert!(joined, "opening the link just made Jo a member");
    assert_eq!(view.investigators, before.investigators, "Jo holds nothing");
    for ws in [&mut members.tal_ws, &mut members.sam_ws] {
        let (_, view, joined) = recv_page(ws).await;
        assert!(!joined);
        let names: Vec<&str> = view
            .membership
            .members
            .iter()
            .map(|member| member.display_name.as_str())
            .collect();
        assert_eq!(names, [TEST_ACCOUNT, OTHER_ACCOUNT, JO]);
    }
}

#[tokio::test]
async fn a_lobby_command_after_begin_campaign_is_refused_and_changes_nothing() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    let before = begin_seen_by_both(&mut members).await;

    take(&mut members.sam_ws, &wendy_adams::CODE).await;
    assert_eq!(recv_refusal(&mut members.sam_ws).await, LobbyRefusal::Begun);
    common::send(
        &mut members.sam_ws,
        &ClientMessage::GiveUp {
            investigator: daisy_walker::CODE,
        },
    )
    .await;
    assert_eq!(recv_refusal(&mut members.sam_ws).await, LobbyRefusal::Begun);
    common::send(&mut members.sam_ws, &ClientMessage::Leave).await;
    assert_eq!(recv_refusal(&mut members.sam_ws).await, LobbyRefusal::Begun);
    common::send(
        &mut members.tal_ws,
        &ClientMessage::Remove {
            member: members.sam,
        },
    )
    .await;
    assert_eq!(recv_refusal(&mut members.tal_ws).await, LobbyRefusal::Begun);

    // Tal's next command is applied after the refused ones, so anything they
    // changed would show in the page it brings.
    set_lead(&mut members.tal_ws, &daisy_walker::CODE).await;
    let (_, after, _) = recv_page(&mut members.sam_ws).await;
    assert_eq!(after, before);
}

/// Roland asks for a random basic weakness from an empty pool: Begin campaign
/// is refused, and the lobby is still there.
#[tokio::test]
async fn a_begin_the_weakness_pool_is_too_small_for_is_refused_and_the_lobby_stays() {
    let mut members = tal_and_sam_at_the_gathering(no_random_weakness()).await;
    daisy_roland_agnes(&mut members).await;
    random_weakness_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;

    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;

    assert_eq!(
        recv_refusal(&mut members.tal_ws).await,
        LobbyRefusal::WeaknessPoolShortfall {
            needed: 1,
            available: 0
        }
    );
    // Still a lobby: a Take is applied.
    take(&mut members.sam_ws, &wendy_adams::CODE).await;
    assert!(matches!(
        common::recv_within(&mut members.sam_ws).await,
        ServerMessage::Lobby { .. }
    ));
}

/// A record whose bag holds only the Elder Sign, which no difficulty's bag
/// is: a game that starts with it started from the stored record.
fn elder_sign_record() -> CampaignRecord {
    CampaignRecord::new(Difficulty::Standard, ChaosBag::new([ChaosToken::ElderSign]))
}

/// Store `record` as the campaign `campaign_id`'s, in place of the one Begin
/// campaign wrote.
pub(super) async fn store_record(pool: &SqlitePool, campaign_id: &str, record: &CampaignRecord) {
    let json = serde_json::to_string(record).expect("a record serializes");
    store_record_json(pool, campaign_id, &json).await;
}

/// Store `json` as the campaign `campaign_id`'s record, in place of the one
/// Begin campaign wrote.
async fn store_record_json(pool: &SqlitePool, campaign_id: &str, json: &str) {
    let edited = sqlx::query("UPDATE campaigns SET record = ? WHERE campaign_id = ?")
        .bind(json)
        .bind(campaign_id)
        .execute(pool)
        .await
        .expect("store the record");
    assert_eq!(edited.rows_affected(), 1);
}

/// Begun, then a restart, then Start: the game starts from the page and the
/// record the campaign stored.
#[tokio::test]
async fn after_a_restart_start_seats_the_stored_seating_and_lead_with_the_stored_record() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    set_lead(&mut members.tal_ws, &roland_banks::CODE).await;
    let _ = recv_page(&mut members.tal_ws).await;
    store_record(&members.pool, &members.campaign_id, &elder_sign_record()).await;

    let restarted = common::spawn_server_on(members.pool.clone(), server::REGISTRIES).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut tal_ws).await;
    assert_eq!(
        view.lead,
        roland_banks::CODE,
        "the lead survives the restart"
    );
    common::send(&mut tal_ws, &ClientMessage::Start).await;

    let ServerMessage::Hello { state, .. } = common::recv_within(&mut tal_ws).await else {
        panic!("expected the board");
    };
    let names: Vec<&str> = state
        .seating
        .iter()
        .map(|id| state.investigators[id].name.as_str())
        .collect();
    assert_eq!(names, ["Daisy Walker", "Roland Banks", "Agnes Baker"]);
    let lead = state.lead.map(|id| state.investigators[&id].name.as_str());
    assert_eq!(lead, Some("Roland Banks"));
    assert_eq!(
        state.campaign_record().chaos_bag(),
        elder_sign_record().chaos_bag(),
        "the game's record is the stored one"
    );
}

/// A record stored before Begin campaign dealt basic weaknesses: Daisy's
/// entry has no `basic_weaknesses`. It still reads, and Start seats her with
/// none, drawing nothing.
#[tokio::test]
async fn a_record_stored_before_basic_weaknesses_were_dealt_still_reads() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    let record = elder_sign_record().with_investigator(
        daisy_walker::CODE,
        InvestigatorRecord {
            physical_trauma: 1,
            ..InvestigatorRecord::default()
        },
    );
    let mut json = serde_json::to_value(&record).expect("a record serializes");
    let daisys = &mut json["investigators"][daisy_walker::CODE.as_str()];
    assert!(
        daisys
            .as_object_mut()
            .expect("an investigator's record is an object")
            .remove("basic_weaknesses")
            .is_some(),
        "the field to leave out: {daisys}"
    );
    store_record_json(&members.pool, &members.campaign_id, &json.to_string()).await;

    let restarted = common::spawn_server_on(members.pool.clone(), server::REGISTRIES).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let _ = recv_page(&mut tal_ws).await;
    common::send(&mut tal_ws, &ClientMessage::Start).await;

    let ServerMessage::Hello { state, .. } = common::recv_within(&mut tal_ws).await else {
        panic!("expected the board");
    };
    let daisy = &state.campaign_record().investigators()[&daisy_walker::CODE];
    assert_eq!(
        daisy.physical_trauma, 1,
        "the stored record is the one read"
    );
    assert!(daisy.basic_weaknesses.is_empty());
}

/// What every campaign this build can't read comes to, at `addr`: it is
/// listed under Can't resume as stored by an older version, its link is
/// closed as unresumable, and its creator deletes it.
async fn assert_unresumable_and_deletable(addr: SocketAddr, campaign_id: &str) {
    let listing = your_games::listing_for(addr, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    let CampaignEntryState::Unresumable(summary) = &entry.state else {
        panic!("listed as unresumable, got {:?}", entry.state);
    };
    assert_eq!(summary.reason, UnresumableCause::Version);

    let mut ws = common::connect(addr, campaign_id).await;
    common::assert_closed_with(&mut ws, CLOSE_UNRESUMABLE).await;

    assert_eq!(
        delete_as(addr, campaign_id, Some(TEST_ACCOUNT)).await,
        StatusCode::NO_CONTENT
    );
    assert!(your_games::listing_for(addr, OTHER_ACCOUNT)
        .await
        .is_empty());
}

#[tokio::test]
async fn a_campaign_whose_record_this_build_cant_read_is_unresumable_and_deletable() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    sqlx::query("UPDATE campaigns SET record_format = 99 WHERE campaign_id = ?")
        .bind(&members.campaign_id)
        .execute(&members.pool)
        .await
        .expect("store another format");

    let restarted = common::spawn_server(members.pool.clone()).await;

    assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn a_campaign_this_build_doesnt_know_is_unresumable_and_deletable() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    sqlx::query("UPDATE campaigns SET campaign = 'no-such-campaign' WHERE campaign_id = ?")
        .bind(&members.campaign_id)
        .execute(&members.pool)
        .await
        .expect("store a campaign this build doesn't know");

    let restarted = common::spawn_server(members.pool.clone()).await;

    assert_unresumable_and_deletable(restarted, &members.campaign_id).await;
}

#[tokio::test]
async fn the_home_page_lists_a_begun_campaign_between_scenarios_with_its_next_scenario() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;

    let listing = your_games::listing_for(members.addr, OTHER_ACCOUNT).await;

    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    assert_eq!(entry.state, CampaignEntryState::CampaignPage);
    assert_eq!(entry.scenario_id.as_str(), TEST_SCENARIO_ID);
    let holders: Vec<_> = entry
        .investigators
        .iter()
        .map(|investigator| {
            (
                investigator.investigator.clone(),
                investigator.holder,
                investigator.lead,
            )
        })
        .collect();
    assert_eq!(
        holders,
        [
            (daisy_walker::CODE, Some(members.sam), true),
            (roland_banks::CODE, Some(members.tal), false),
            (agnes_baker::CODE, Some(members.tal), false)
        ]
    );
}
