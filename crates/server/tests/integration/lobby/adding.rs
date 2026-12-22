//! Adding and removing investigators on the campaign page: a member
//! pastes a deck into the page's add box, and its investigator joins the
//! campaign at the end of the seating, unready. Their first ready mark draws
//! their random basic weakness, a late joiner's, from the pool less the
//! copies investigators still alive hold. The holder or the creator removes
//! an investigator not yet used, and their record entry stays, so adding them
//! again gives them back the same weakness.
//!
//! Most tests begin Night of the Zealot with Tal's Roland alone on the two-card
//! weakness pool, so one copy is left for Sam's Wendy and her draw is known.
//! Those that need a used investigator finish the finishing scenario first.

use card_dsl::card_data::CardCode;
use cards::decklist::DeckWarning;
use cards::impls::{amnesia, daisy_walker, roland_banks, silver_twilight_acolyte, wendy_adams};
use cards::weakness_pool::PoolShortfall;
use game_core::state::InvestigatorRecord;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::lobby::DeckRefusal;
use protocol::ClientMessage;
use serde_json::json;

use super::{
    begin_seen_by_both, deck_link, edited, page_now, page_seen_by_both, pick_seen_by_both,
    recv_page, recv_page_refusal, rows, serve_deck, set_ready, tal_and_sam_at_the_gathering, Row,
    TwoMembers,
};
use crate::common::arkham_build::{DAISY_STARTER, WENDY_STARTER};
use crate::common::finishing::FINISHING_CAMPAIGN;
use crate::common::{self, Client, OTHER_ACCOUNT, TWO_WEAKNESSES};
use crate::scenario_result;

/// Send an `AddInvestigator` of `pasted` on `ws`.
pub(crate) async fn add_investigator(ws: &mut Client, pasted: &str) {
    common::send(
        ws,
        &ClientMessage::AddInvestigator {
            pasted: pasted.to_string(),
        },
    )
    .await;
}

/// Send a `RemoveInvestigator` of `investigator` on `ws`.
pub(crate) async fn remove_investigator(ws: &mut Client, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::RemoveInvestigator {
            investigator: investigator.clone(),
        },
    )
    .await;
}

/// Sam pastes the link to Wendy's starter deck into the add box, and both
/// sockets read the page it brings. Returns the view Tal's socket was sent.
pub(crate) async fn sam_adds_wendy(members: &mut TwoMembers) -> CampaignPageView {
    page_seen_by_both(members, false, async |ws| {
        add_investigator(ws, &deck_link(WENDY_STARTER)).await;
    })
    .await
}

/// Tal's Roland alone, begun on Night of the Zealot with the two-card pool:
/// one copy is left for a late joiner.
async fn rolands_campaign() -> TwoMembers {
    let mut members = tal_and_sam_at_the_gathering(TWO_WEAKNESSES).await;
    pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    begin_seen_by_both(&mut members).await;
    members
}

/// The basic weaknesses `view`'s record holds for `investigator`.
fn weaknesses(view: &CampaignPageView, investigator: &CardCode) -> Vec<CardCode> {
    view.records
        .get(investigator)
        .map(|entry| entry.basic_weaknesses.clone())
        .unwrap_or_default()
}

/// The copy of the two-card pool Roland wasn't dealt.
fn the_other_copy(view: &CampaignPageView) -> CardCode {
    match weaknesses(view, &roland_banks::CODE).as_slice() {
        [dealt] if *dealt == amnesia::CODE => silver_twilight_acolyte::CODE,
        [dealt] if *dealt == silver_twilight_acolyte::CODE => amnesia::CODE,
        other => panic!("Roland was dealt one of the pool: {other:?}"),
    }
}

/// `glossary/Campaign_Play.md`: *"That player begins as if it were his or
/// her first scenario in the campaign, with no experience and no trauma."*
/// After the finishing scenario, Wendy joins at the end of the seating,
/// unready, held by Sam, with a blank record entry.
#[tokio::test]
async fn an_investigator_added_after_a_scenario_is_unready_at_the_end_with_no_experience_or_trauma()
{
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    let view = sam_adds_wendy(&mut members).await;
    assert_eq!(
        rows(&view),
        [
            Row::of(roland_banks::CODE, members.tal),
            Row::of(daisy_walker::CODE, members.sam),
            Row::of(wendy_adams::CODE, members.sam),
        ]
    );
    assert_eq!(
        view.records.get(&wendy_adams::CODE),
        Some(&InvestigatorRecord::default()),
        "no experience, no trauma, and no weakness until her first mark"
    );
    assert_eq!(view.investigators[2].first_seated_for, None, "not used yet");
}

/// arkham.build calls the deck Sam adds Wendy with `too_few_cards`: the page
/// both members are sent says so, and so does the page a restarted server
/// reads back.
#[tokio::test]
async fn an_added_decks_problem_is_a_warning_both_members_are_sent_and_a_restart_keeps() {
    let mut members = rolands_campaign().await;
    let half_done = edited(WENDY_STARTER, |deck| {
        deck["problem"] = json!("too_few_cards");
    });
    let link = serve_deck(&members, "wendyHalfDone1", half_done);

    add_investigator(&mut members.sam_ws, &link).await;
    let (_, sams, _) = recv_page(&mut members.sam_ws).await;
    let (_, tals, _) = recv_page(&mut members.tal_ws).await;

    let restarted = common::spawn_server_on(members.pool.clone(), TWO_WEAKNESSES).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let (_, stored, _) = recv_page(&mut ws).await;

    for view in [sams, tals, stored] {
        assert_eq!(view.investigators[1].investigator, wendy_adams::CODE);
        assert_eq!(
            view.investigators[1].decklist.warnings,
            [DeckWarning::Problem {
                problem: "too_few_cards".to_string()
            }]
        );
    }
}

/// A deck for an investigator a Start has seated is refused, and so
/// is a deck for one another member holds. Neither changes the page.
#[tokio::test]
async fn a_deck_for_an_investigator_already_used_or_already_held_is_refused() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    add_investigator(&mut members.tal_ws, &deck_link(DAISY_STARTER)).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        }
    );

    let _ = sam_adds_wendy(&mut members).await;
    add_investigator(&mut members.tal_ws, &deck_link(WENDY_STARTER)).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::Taken {
            investigator: wendy_adams::CODE,
            by: members.sam
        }
    );
    super::assert_still_open(&mut members.sam_ws).await;
}

/// The lobby's import refusals reach the page's add box too, as a refused
/// deck.
#[tokio::test]
async fn a_paste_that_isnt_a_deck_is_refused_as_the_lobby_refuses_it() {
    let mut members = rolands_campaign().await;
    add_investigator(&mut members.sam_ws, "not a link").await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::DeckRefused(DeckRefusal::NotALink)
    );
}

/// Wendy's first ready mark draws the one copy Roland
/// wasn't dealt. Removed and added again after a restart, she has it back, and
/// her next mark draws nothing: the pool is empty, so a second draw would be
/// refused.
#[tokio::test]
async fn the_first_ready_mark_draws_a_weakness_and_removing_and_re_adding_keeps_it_across_a_restart(
) {
    let mut members = rolands_campaign().await;
    let view = sam_adds_wendy(&mut members).await;
    let left = the_other_copy(&view);
    assert_eq!(weaknesses(&view, &wendy_adams::CODE), []);

    set_ready(&mut members.sam_ws, &wendy_adams::CODE, true).await;
    let _ = recv_page(&mut members.sam_ws).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_eq!(weaknesses(&view, &wendy_adams::CODE), vec![left.clone()]);
    assert!(view.investigators[1].ready);

    remove_investigator(&mut members.sam_ws, &wendy_adams::CODE).await;
    let _ = recv_page(&mut members.sam_ws).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_eq!(
        rows(&view),
        [Row::of(roland_banks::CODE, members.tal).marked_ready()],
        "Wendy is gone"
    );

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server_importing(
        members.pool.clone(),
        TWO_WEAKNESSES,
        members.arkham_build.base(),
    )
    .await;
    let mut sam_ws = common::connect_as(restarted, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_page(&mut sam_ws).await;

    add_investigator(&mut sam_ws, &deck_link(WENDY_STARTER)).await;
    let (_, view, _) = recv_page(&mut sam_ws).await;
    assert_eq!(
        weaknesses(&view, &wendy_adams::CODE),
        vec![left.clone()],
        "re-adding her reads her record entry back"
    );
    assert!(!view.investigators[1].ready, "added again, unready");

    set_ready(&mut sam_ws, &wendy_adams::CODE, true).await;
    let (_, view, _) = recv_page(&mut sam_ws).await;
    assert!(view.investigators[1].ready, "no second draw to refuse");
    assert_eq!(weaknesses(&view, &wendy_adams::CODE), [left]);
}

/// With both copies of the pool held by investigators alive, a late
/// joiner's first mark is refused with the shortfall, and she stays unready.
#[tokio::test]
async fn a_first_ready_mark_with_nothing_left_in_the_pool_is_refused_with_the_shortfall() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = sam_adds_wendy(&mut members).await;

    set_ready(&mut members.sam_ws, &wendy_adams::CODE, true).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::WeaknessPoolShortfall(PoolShortfall {
            needed: 1,
            available: 0
        })
    );

    let view = page_now(&members).await;
    assert!(!view.investigators[2].ready);
    assert_eq!(weaknesses(&view, &wendy_adams::CODE), []);
}

/// Removing the lead, before the first Start, leaves nobody
/// playing and no lead. The first investigator added then leads.
#[tokio::test]
async fn removing_the_lead_leaves_no_lead_and_the_first_added_leads() {
    let mut members = rolands_campaign().await;

    remove_investigator(&mut members.tal_ws, &roland_banks::CODE).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let (_, view, _) = recv_page(&mut members.sam_ws).await;
    assert!(view.investigators.is_empty());
    assert_eq!(view.lead, None);
    assert_eq!(
        weaknesses(&view, &roland_banks::CODE),
        [],
        "the view lists the record entries of the investigators it has"
    );

    let view = sam_adds_wendy(&mut members).await;
    assert_eq!(view.lead, Some(wendy_adams::CODE));
}

/// Only an investigator not used yet is removed; one a Start seated
/// is refused, and the creator may remove a holder's.
#[tokio::test]
async fn a_used_investigator_cant_be_removed_and_the_creator_may_remove_another_members() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;

    remove_investigator(&mut members.sam_ws, &daisy_walker::CODE).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::Used {
            investigator: daisy_walker::CODE
        }
    );

    let _ = sam_adds_wendy(&mut members).await;
    remove_investigator(&mut members.tal_ws, &wendy_adams::CODE).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let (_, view, _) = recv_page(&mut members.sam_ws).await;
    assert_eq!(
        rows(&view),
        [
            Row::of(roland_banks::CODE, members.tal),
            Row::of(daisy_walker::CODE, members.sam),
        ]
    );
}
