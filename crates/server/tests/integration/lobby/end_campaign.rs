//! Ending a campaign: the creator presses End campaign after the first
//! Start, or nobody at all can play it. Either way every page command is
//! refused from then on, across a restart, and "Your campaigns" lists it as
//! ended.
//!
//! Tal's Roland and Sam's Daisy play the finishing scenario first.

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};
use game_core::state::InvestigatorFate;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::lobby::Direction;
use protocol::{CampaignEntryState, ClientMessage};
use sqlx::SqlitePool;

use super::{deck_link, recv_page, recv_page_refusal, store_record, stored_record, TwoMembers};
use crate::common::arkham_build::WENDY_STARTER;
use crate::common::finishing::{self, FINISHING_CAMPAIGN};
use crate::common::{self, Client, OTHER_ACCOUNT};
use crate::scenario_result;
use crate::your_games;

/// Every page command a member might send about Roland or Daisy, End
/// campaign among them.
fn every_page_command() -> Vec<ClientMessage> {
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
        ClientMessage::RemoveInvestigator {
            investigator: roland_banks::CODE,
        },
        ClientMessage::Start,
        ClientMessage::EndCampaign,
    ]
}

/// Send each of [`every_page_command`] on `ws`, and assert each is refused
/// as ended.
async fn assert_every_command_refused_as_ended(ws: &mut Client) {
    for command in every_page_command() {
        common::send(ws, &command).await;
        assert_eq!(
            recv_page_refusal(ws).await,
            CampaignPageRefusal::Ended,
            "{command:?}"
        );
    }
}

/// The page a new socket of Tal's is sent by a server restarted on the
/// database of `members`, and that socket.
async fn after_a_restart(members: &TwoMembers) -> (CampaignPageView, Client) {
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut ws).await;
    (view, ws)
}

/// What Sam's "Your campaigns" says of the one campaign there is.
async fn listed_state(members: &TwoMembers) -> CampaignEntryState {
    let listing = your_games::listing_for(members.addr, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    entry.state.clone()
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

/// Story 55 and 56: Tal ends the campaign after The finishing scenario. Both
/// members are sent the ended page, every command is refused, and a restart
/// keeps it ended. "Your campaigns" lists it as ended.
#[tokio::test]
async fn after_end_campaign_every_page_command_is_refused_across_a_restart() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    assert_eq!(
        listed_state(&members).await,
        CampaignEntryState::CampaignPage
    );

    common::send(&mut members.tal_ws, &ClientMessage::EndCampaign).await;
    let (_, seen_by_sam, _) = recv_page(&mut members.sam_ws).await;
    let (_, seen_by_tal, _) = recv_page(&mut members.tal_ws).await;
    assert!(seen_by_sam.ended && seen_by_tal.ended);
    assert_every_command_refused_as_ended(&mut members.sam_ws).await;
    assert_every_command_refused_as_ended(&mut members.tal_ws).await;
    assert_eq!(listed_state(&members).await, CampaignEntryState::Ended);

    let (view, mut ws) = after_a_restart(&members).await;
    assert!(view.ended);
    assert_every_command_refused_as_ended(&mut ws).await;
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

/// Story 57: every investigator there is, the core set's five, has been used,
/// and the record says each was killed. Nobody at all can play, so the page
/// has ended without End campaign: it refuses every command, and "Your
/// campaigns" lists it as ended.
#[tokio::test]
async fn a_campaign_nobody_can_play_refuses_every_page_command_and_is_listed_as_ended() {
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
    assert!(view.ended);
    assert_every_command_refused_as_ended(&mut ws).await;
    assert_eq!(listed_state(&members).await, CampaignEntryState::Ended);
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
    assert!(!view.ended);
    common::send(&mut ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut ws).await,
        CampaignPageRefusal::NobodyPlaying
    );
}
