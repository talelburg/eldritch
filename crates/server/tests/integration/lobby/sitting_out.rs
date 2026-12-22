//! Sitting out and returning on the campaign page: the holder or the
//! creator sits a used investigator out of the next scenario, Start seats only
//! those playing, and the investigator returns later with their record, in
//! their place in the seating. The lead moves to the first investigator
//! playing when the lead stops playing.
//!
//! Tal's Roland and Sam's Daisy play the finishing scenario first, so both
//! are used; a test that plays a third scenario plays the unending campaign.

use card_dsl::card_data::CardCode;
use cards::impls::{daisy_walker, roland_banks};
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorFate};
use protocol::campaign_page::CampaignPageRefusal;
use protocol::ClientMessage;

use super::{
    after_a_restart, begin_seen_by_both, daisy_roland_agnes, decline_every_offer, page_now,
    page_seen_by_both, recv_page_refusal, return_to_play, rows, sit_out, store_record,
    stored_record, tal_and_sam, Row, TwoMembers,
};
use crate::common;
use crate::common::finishing::{
    FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID, FOLLOWING_SCENARIO_ID, UNENDING_CAMPAIGN,
};
use crate::scenario_result::{self, Board};

/// The investigators a board seats, in seating order.
fn seated(board: &Board) -> Vec<CardCode> {
    board
        .state
        .seating
        .iter()
        .map(|id| board.state.investigators[id].investigator_card.code.clone())
        .collect()
}

/// Daisy sits the following scenario out, Start seats Roland
/// alone, and she comes back for the third with the mental trauma The
/// finishing scenario left her, unready, in her old place.
#[tokio::test]
async fn an_investigator_who_sat_out_a_scenario_returns_with_their_trauma_unready_in_their_place() {
    let mut members = scenario_result::begun_of(&UNENDING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let traumatised = stored_record(&members.pool, &members.campaign_id)
        .await
        .investigator_entry(&daisy_walker::CODE);
    assert_eq!(traumatised.mental_trauma, 1, "Daisy led last, so took it");

    let view = page_seen_by_both(&mut members, false, async |ws| {
        sit_out(ws, &daisy_walker::CODE).await;
    })
    .await;
    assert_eq!(
        rows(&view),
        [
            Row::of(roland_banks::CODE, members.tal),
            Row::of(daisy_walker::CODE, members.sam).sat_out(),
        ]
    );

    decline_every_offer(&mut members).await;
    let board = scenario_result::start(&mut members).await;
    assert_eq!(seated(&board), [roland_banks::CODE], "Daisy sits it out");
    let board = scenario_result::resign(&mut members, board, 1).await;
    assert!(board.state.ending.is_some(), "Roland resigned alone");
    let _ = scenario_result::finish_page(&mut members).await;

    let view = page_seen_by_both(&mut members, false, async |ws| {
        return_to_play(ws, &daisy_walker::CODE).await;
    })
    .await;
    assert_eq!(
        rows(&view),
        [
            Row::of(roland_banks::CODE, members.tal),
            Row::of(daisy_walker::CODE, members.sam),
        ],
        "Daisy is back in her place, unready"
    );

    decline_every_offer(&mut members).await;
    let board = scenario_result::start(&mut members).await;
    assert_eq!(seated(&board), [roland_banks::CODE, daisy_walker::CODE]);
    let game_id = scenario_result::last_game(&members.pool, &members.campaign_id).await;
    let inputs = common::stored_inputs(&members.pool, &game_id).await;
    assert_eq!(
        inputs
            .campaign_record
            .investigator_entry(&daisy_walker::CODE)
            .mental_trauma,
        1,
        "Daisy returns with her trauma"
    );
}

/// The scenario each of the page's investigators was first seated for, as a
/// new socket of Tal's is sent it.
async fn first_seated_for(members: &TwoMembers) -> Vec<Option<String>> {
    page_now(members)
        .await
        .investigators
        .into_iter()
        .map(|seated| seated.first_seated_for.map(|id| id.as_str().to_owned()))
        .collect()
}

/// Start records the scenario it first seated each investigator for, and a
/// later Start doesn't change it.
#[tokio::test]
async fn start_records_the_scenario_each_investigator_was_first_seated_for() {
    let mut members = scenario_result::begun_of(&UNENDING_CAMPAIGN).await;
    assert_eq!(
        first_seated_for(&members).await,
        [None, None],
        "nobody is used before the first Start"
    );

    let _ = scenario_result::finish(&mut members).await;
    let first = Some(FINISHING_SCENARIO_ID.to_owned());
    assert_eq!(
        first_seated_for(&members).await,
        [first.clone(), first.clone()]
    );

    decline_every_offer(&mut members).await;
    let board = scenario_result::finish(&mut members).await;
    assert_eq!(
        board.state.scenario_id.as_ref().map(ScenarioId::as_str),
        Some(FOLLOWING_SCENARIO_ID)
    );
    assert_eq!(first_seated_for(&members).await, [first.clone(), first]);
}

/// Roland leads, and when Tal sits him out, Daisy, the first
/// investigator playing, leads. A restart keeps both.
#[tokio::test]
async fn the_lead_moves_to_the_first_investigator_playing_when_the_lead_sits_out() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    let view = page_seen_by_both(&mut members, true, async |ws| {
        sit_out(ws, &roland_banks::CODE).await;
    })
    .await;
    assert_eq!(view.lead, Some(daisy_walker::CODE));

    let (view, _) = after_a_restart(&members).await;
    assert_eq!(view.lead, Some(daisy_walker::CODE));
    assert_eq!(
        rows(&view),
        [
            Row::of(roland_banks::CODE, members.tal).sat_out(),
            Row::of(daisy_walker::CODE, members.sam),
        ]
    );
}

/// With nobody playing there is no lead and Start is refused; the
/// first investigator to return leads.
#[tokio::test]
async fn start_is_refused_with_nobody_playing_and_the_first_to_return_leads() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    for investigator in [roland_banks::CODE, daisy_walker::CODE] {
        page_seen_by_both(&mut members, true, async |ws| {
            sit_out(ws, &investigator).await;
        })
        .await;
    }

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NobodyPlaying
    );

    let view = page_seen_by_both(&mut members, false, async |ws| {
        return_to_play(ws, &daisy_walker::CODE).await;
    })
    .await;
    assert_eq!(view.lead, Some(daisy_walker::CODE));
}

/// `record` with Roland killed, as a resolution that kills him leaves it.
fn with_roland_killed(record: &CampaignRecord) -> CampaignRecord {
    scenario_result::with_entry(record, &roland_banks::CODE, |roland| {
        roland.physical_trauma = 9;
        roland.fate = InvestigatorFate::Killed;
    })
}

/// The record says Roland, the lead, was
/// killed. When the page is read the lead is Daisy, Roland stays a row, and
/// he can neither return nor sit out.
#[tokio::test]
async fn a_killed_lead_moves_when_the_page_is_read_and_a_killed_investigator_cant_return() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let killed = with_roland_killed(&stored_record(&members.pool, &members.campaign_id).await);
    store_record(&members.pool, &members.campaign_id, &killed).await;

    let (view, mut ws) = after_a_restart(&members).await;
    assert_eq!(view.lead, Some(daisy_walker::CODE));
    assert_eq!(view.investigators[0].investigator, roland_banks::CODE);
    assert_eq!(view.investigators[0].fate, InvestigatorFate::Killed);

    let killed = || CampaignPageRefusal::Killed {
        investigator: roland_banks::CODE,
    };
    return_to_play(&mut ws, &roland_banks::CODE).await;
    assert_eq!(recv_page_refusal(&mut ws).await, killed());
    sit_out(&mut ws, &roland_banks::CODE).await;
    assert_eq!(recv_page_refusal(&mut ws).await, killed());
}

/// Only an investigator a Start has seated sits out: one not used yet would
/// be removed instead.
#[tokio::test]
async fn an_investigator_not_used_yet_cant_sit_out() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;

    sit_out(&mut members.sam_ws, &daisy_walker::CODE).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::NotUsed {
            investigator: daisy_walker::CODE
        }
    );
}
