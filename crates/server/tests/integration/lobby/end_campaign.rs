//! Ending a campaign: the creator presses End campaign after the first
//! Start, or nobody at all can play it. Either way every page command is
//! refused from then on, across a restart, and "Your campaigns" lists it as
//! finished, saying which.
//!
//! Tal's Roland and Sam's Daisy play the finishing scenario first.

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorFate;
use protocol::campaign_page::{CampaignPageRefusal, Ended};
use protocol::deck_update::CheckNumber;
use protocol::lobby::Direction;
use protocol::offer::OfferAnswer;
use protocol::{AccountId, CampaignEntryState, ClientMessage, HowItEnded};
use sqlx::SqlitePool;

use super::{
    after_a_restart, deck_link, recv_page, recv_page_refusal, store_record, stored_record,
    TwoMembers,
};
use crate::common::arkham_build::WENDY_STARTER;
use crate::common::finishing::{FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID};
use crate::common::{self, Client};
use crate::scenario_result;

/// Every page command a member might send about Roland or Daisy, or about
/// Sam, the member `sam`, End campaign among them.
pub(crate) fn every_page_command(sam: AccountId) -> Vec<ClientMessage> {
    vec![
        ClientMessage::SetReady {
            investigator: daisy_walker::CODE,
            ready: true,
        },
        ClientMessage::MoveInSeating {
            investigator: roland_banks::CODE,
            direction: Direction::Later,
        },
        ClientMessage::SetLead {
            investigator: daisy_walker::CODE,
        },
        ClientMessage::SitOut {
            investigator: roland_banks::CODE,
        },
        ClientMessage::ReturnToPlay {
            investigator: roland_banks::CODE,
        },
        ClientMessage::AddInvestigator {
            pasted: deck_link(WENDY_STARTER),
        },
        ClientMessage::CheckDeckUpdate {
            check: CheckNumber(1),
            investigator: daisy_walker::CODE,
            pasted: None,
        },
        ClientMessage::ConfirmDeckUpdate {
            check: CheckNumber(1),
            investigator: daisy_walker::CODE,
        },
        ClientMessage::RemoveInvestigator {
            investigator: roland_banks::CODE,
        },
        ClientMessage::AnswerOffer {
            offer: 0,
            answer: OfferAnswer::Declined,
        },
        ClientMessage::HandOver {
            investigator: roland_banks::CODE,
            to: sam,
        },
        ClientMessage::HandOverCreator { to: sam },
        ClientMessage::LeaveCampaign,
        ClientMessage::RemoveMember { member: sam },
        ClientMessage::Start,
        ClientMessage::EndCampaign,
    ]
}

/// Send each of [`every_page_command`], about Sam, the member `sam`, on
/// `ws`, and assert each is refused as ended.
async fn assert_every_command_refused_as_ended(ws: &mut Client, sam: AccountId) {
    for command in every_page_command(sam) {
        common::send(ws, &command).await;
        assert_eq!(
            recv_page_refusal(ws).await,
            CampaignPageRefusal::Ended,
            "{command:?}"
        );
    }
}

/// What Sam's "Your campaigns" says of the one campaign there is.
async fn listed_state(members: &TwoMembers) -> CampaignEntryState {
    scenario_result::listed_state(members.addr).await
}

/// Listed as ended `how`, after the finishing scenario.
fn ended(how: HowItEnded) -> CampaignEntryState {
    CampaignEntryState::Ended {
        after: Some(ScenarioId::new(FINISHING_SCENARIO_ID)),
        how,
    }
}

#[tokio::test]
async fn end_campaign_is_refused_before_the_first_start_and_to_anyone_but_the_creator() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    common::send(&mut members.tal_ws, &ClientMessage::EndCampaign).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotStartedYet
    );

    let _ = scenario_result::finish(&mut members).await;
    common::send(&mut members.sam_ws, &ClientMessage::EndCampaign).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::NotCreator
    );
}

/// Tal ends the campaign after The finishing scenario. Both
/// members are sent the ended page, every command is refused, and a restart
/// keeps it ended. "Your campaigns" lists it as ended by the players.
#[tokio::test]
async fn after_end_campaign_every_page_command_is_refused_across_a_restart() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let before = listed_state(&members).await;
    assert!(
        matches!(before, CampaignEntryState::BetweenScenarios { .. }),
        "listed between scenarios, got {before:?}"
    );

    common::send(&mut members.tal_ws, &ClientMessage::EndCampaign).await;
    let (_, seen_by_sam, _) = recv_page(&mut members.sam_ws).await;
    let (_, seen_by_tal, _) = recv_page(&mut members.tal_ws).await;
    let (ended_at,): (i64,) = sqlx::query_as("SELECT ended_at FROM campaigns")
        .fetch_one(&members.pool)
        .await
        .expect("one campaign, ended");
    let by_the_players = Some(Ended {
        how: HowItEnded::ByThePlayers,
        at: ended_at,
    });
    assert_eq!(seen_by_sam.ended(), by_the_players.as_ref());
    assert_eq!(seen_by_tal, seen_by_sam);
    assert_every_command_refused_as_ended(&mut members.sam_ws, members.sam).await;
    assert_every_command_refused_as_ended(&mut members.tal_ws, members.sam).await;
    assert_eq!(
        listed_state(&members).await,
        ended(HowItEnded::ByThePlayers)
    );

    let (view, mut ws) = after_a_restart(&members).await;
    assert_eq!(view.ended(), by_the_players.as_ref());
    assert_every_command_refused_as_ended(&mut ws, members.sam).await;
}

/// Store a used investigator `investigator` for the campaign `campaign_id`,
/// at the end of the seating: Roland's row, deck and holder, as if a Start had
/// seated them. Play can't reach a campaign that used every investigator
/// quickly.
async fn store_used(pool: &SqlitePool, campaign_id: &str, investigator: &CardCode) {
    let stored = sqlx::query(
        "INSERT INTO campaign_investigators \
         (campaign_id, investigator, holder, position, decklist, taboo, link, \
          deck_name, notes, warnings, ready, sitting_out, first_seated_for) \
         SELECT campaign_id, ?, holder, \
          (SELECT MAX(position) + 1 FROM campaign_investigators WHERE campaign_id = ?), \
          decklist, taboo, link, deck_name, notes, warnings, 0, 0, first_seated_for \
         FROM campaign_investigators WHERE campaign_id = ? AND investigator = ?",
    )
    .bind(investigator.as_str())
    .bind(campaign_id)
    .bind(campaign_id)
    .bind(roland_banks::CODE.as_str())
    .execute(pool)
    .await
    .expect("store the investigator");
    assert_eq!(stored.rows_affected(), 1);
}

/// Every investigator there is, the core set's five, has been used,
/// and the record says each was killed. Nobody at all can play, so the page
/// has ended without End campaign: it refuses every command, and "Your
/// campaigns" lists it as lost.
#[tokio::test]
async fn a_campaign_nobody_can_play_refuses_every_page_command_and_is_listed_as_lost() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let others = [skids_otoole::CODE, agnes_baker::CODE, wendy_adams::CODE];
    for investigator in &others {
        store_used(&members.pool, &members.campaign_id, investigator).await;
    }
    let all_five = [roland_banks::CODE, daisy_walker::CODE]
        .into_iter()
        .chain(others);
    let killed = all_five.fold(
        stored_record(&members.pool, &members.campaign_id).await,
        |record, investigator| {
            scenario_result::with_entry(&record, &investigator, |entry| {
                entry.fate = InvestigatorFate::Killed;
            })
        },
    );
    store_record(&members.pool, &members.campaign_id, &killed).await;

    let (view, mut ws) = after_a_restart(&members).await;
    let last_finish = view.so_far.last_finished().map(|last| last.finished_at);
    let how = HowItEnded::NobodyCanPlay;
    assert_eq!(
        view.ended().cloned(),
        last_finish.map(|at| Ended { how, at })
    );
    assert_every_command_refused_as_ended(&mut ws, members.sam).await;
    assert_eq!(listed_state(&members).await, ended(how));
}

/// With one investigator not yet used, a campaign whose investigators are all
/// killed hasn't ended: someone can still play.
#[tokio::test]
async fn a_campaign_with_an_investigator_not_yet_used_has_not_ended() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let killed = [roland_banks::CODE, daisy_walker::CODE].into_iter().fold(
        stored_record(&members.pool, &members.campaign_id).await,
        |record, investigator| {
            scenario_result::with_entry(&record, &investigator, |entry| {
                entry.fate = InvestigatorFate::Killed;
            })
        },
    );
    store_record(&members.pool, &members.campaign_id, &killed).await;

    let (view, mut ws) = after_a_restart(&members).await;
    assert_eq!(view.ended(), None);
    common::send(&mut ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut ws).await,
        CampaignPageRefusal::NobodyPlaying
    );
}
