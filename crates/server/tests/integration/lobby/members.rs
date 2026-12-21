//! Members and the creator between scenarios (#1741): an investigator handed
//! to another member, a member leaving or removed, and the creator's role
//! handed on.
//!
//! A member who leaves keeps their used investigators, sitting out and still
//! held by them, and loses those not yet used. The creator never leaves and is
//! never removed until they have handed the role to another member, who from
//! then on presses Start and may delete the campaign.
//!
//! Tal's Roland, picked first so he leads, and Sam's Daisy begin the finishing
//! campaign. A test that needs them used finishes its scenario first.

use card_dsl::card_data::CardCode;
use cards::impls::{daisy_walker, roland_banks, wendy_adams};
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::{AccountId, ClientMessage, CLOSE_NO_LONGER_A_MEMBER};
use reqwest::StatusCode;

use super::adding::add_investigator;
use super::{
    deck_link, delete_as, ready_everyone, recv_hello, recv_page, recv_page_refusal, return_to_play,
    TwoMembers,
};
use crate::common::arkham_build::WENDY_STARTER;
use crate::common::finishing::{self, FINISHING_CAMPAIGN};
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT};
use crate::scenario_result;

/// Send a `HandOver` of `investigator` to `to` on `ws`.
async fn hand_over(ws: &mut Client, investigator: &CardCode, to: AccountId) {
    common::send(
        ws,
        &ClientMessage::HandOver {
            investigator: investigator.clone(),
            to,
        },
    )
    .await;
}

/// Each investigator of `view`, in seating order, with their holder, whether
/// they sit out and whether they are ready.
fn rows(view: &CampaignPageView) -> Vec<(CardCode, AccountId, bool, bool)> {
    view.investigators
        .iter()
        .map(|seated| {
            (
                seated.investigator.clone(),
                seated.holder,
                seated.sitting_out,
                seated.ready,
            )
        })
        .collect()
}

/// The page a new socket of Tal's is sent from a server started afresh on the
/// campaign's database: what was stored.
async fn after_a_restart(members: &TwoMembers) -> CampaignPageView {
    let addr =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut ws = common::connect(addr, &members.campaign_id).await;
    recv_page(&mut ws).await.1
}

/// Story 7 and 44: after the finishing scenario, Roland and Daisy are marked
/// ready, then Tal hands Roland to Sam. Sam holds him from then on, a restart
/// included, and his mark is taken back, so Sam confirms the deck he has just
/// been given. Daisy's stays.
#[tokio::test]
async fn a_handover_between_scenarios_changes_the_holder_and_takes_the_ready_mark_back() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    ready_everyone(&mut members).await;

    hand_over(&mut members.tal_ws, &roland_banks::CODE, members.sam).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let (_, view, _) = recv_page(&mut members.sam_ws).await;
    let handed = [
        (roland_banks::CODE, members.sam, false, false),
        (daisy_walker::CODE, members.sam, false, true),
    ];
    assert_eq!(rows(&view), handed);
    assert_eq!(rows(&after_a_restart(&members).await), handed);
}

/// Story 45 and 46: Sam adds Wendy after the finishing scenario, then leaves.
/// Daisy, whom a Start seated, sits out, still Sam's; Wendy, not yet used, is
/// removed. Daisy led, so the lead moves to Roland. Sam's socket closes, and
/// opening the link again gets Daisy back.
#[tokio::test]
async fn a_member_who_leaves_keeps_their_used_investigators_sitting_out_and_loses_the_rest() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    add_investigator(&mut members.sam_ws, &deck_link(WENDY_STARTER)).await;
    let _ = recv_page(&mut members.sam_ws).await;
    let _ = recv_page(&mut members.tal_ws).await;
    common::send(
        &mut members.tal_ws,
        &ClientMessage::SetLead {
            investigator: daisy_walker::CODE,
        },
    )
    .await;
    let _ = recv_page(&mut members.tal_ws).await;
    let _ = recv_page(&mut members.sam_ws).await;

    common::send(&mut members.sam_ws, &ClientMessage::LeaveCampaign).await;

    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_sam_left(&view, &members);
    common::assert_closed_with(&mut members.sam_ws, CLOSE_NO_LONGER_A_MEMBER).await;
    assert_sam_left(&after_a_restart(&members).await, &members);

    let mut sam_again = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let (_, view, joined) = recv_page(&mut sam_again).await;
    assert!(joined, "opening the link made Sam a member again");
    assert_eq!(view.investigators[1].holder, members.sam, "Daisy is Sam's");
    let _ = recv_page(&mut members.tal_ws).await;
    return_to_play(&mut sam_again, &daisy_walker::CODE).await;
    let (_, view, _) = recv_page(&mut sam_again).await;
    assert_eq!(
        rows(&view),
        [
            (roland_banks::CODE, members.tal, false, false),
            (daisy_walker::CODE, members.sam, false, false),
        ],
        "Daisy plays again"
    );
}

/// What Tal's page shows once Sam has left or been removed: Tal alone, Daisy
/// sitting out and still Sam's, no Wendy, and Roland leading.
fn assert_sam_left(view: &CampaignPageView, members: &TwoMembers) {
    let accounts: Vec<AccountId> = view
        .membership
        .members
        .iter()
        .map(|member| member.account)
        .collect();
    assert_eq!(accounts, [members.tal]);
    assert_eq!(
        rows(view),
        [
            (roland_banks::CODE, members.tal, false, false),
            (daisy_walker::CODE, members.sam, true, false),
        ],
        "Daisy sits out, still Sam's, and Wendy is gone"
    );
    assert!(
        !view
            .investigators
            .iter()
            .any(|seated| seated.investigator == wendy_adams::CODE),
        "Wendy, not yet used, is removed"
    );
    assert_eq!(view.lead, Some(roland_banks::CODE), "the lead moves");
}

/// Story 47: the creator removing Sam does what Sam leaving does.
#[tokio::test]
async fn the_creator_removing_a_member_does_what_their_leaving_does() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    add_investigator(&mut members.sam_ws, &deck_link(WENDY_STARTER)).await;
    let _ = recv_page(&mut members.sam_ws).await;
    let _ = recv_page(&mut members.tal_ws).await;
    common::send(
        &mut members.tal_ws,
        &ClientMessage::SetLead {
            investigator: daisy_walker::CODE,
        },
    )
    .await;
    let _ = recv_page(&mut members.tal_ws).await;
    let _ = recv_page(&mut members.sam_ws).await;

    common::send(
        &mut members.tal_ws,
        &ClientMessage::RemoveMember {
            member: members.sam,
        },
    )
    .await;

    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_sam_left(&view, &members);
    common::assert_closed_with(&mut members.sam_ws, CLOSE_NO_LONGER_A_MEMBER).await;
}

/// Story 48 and 49: Tal can neither leave nor be removed. Once Tal hands the
/// role to Sam, Sam can't leave, Tal can't Start, and Sam presses Start.
#[tokio::test]
async fn the_creator_stays_until_they_hand_the_role_on_and_then_the_new_creator_starts() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    common::send(&mut members.tal_ws, &ClientMessage::LeaveCampaign).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::CreatorStays
    );
    common::send(
        &mut members.tal_ws,
        &ClientMessage::RemoveMember {
            member: members.tal,
        },
    )
    .await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::CreatorStays
    );

    hand_over_the_role_to_sam(&mut members).await;
    common::send(&mut members.sam_ws, &ClientMessage::LeaveCampaign).await;
    assert_eq!(
        recv_page_refusal(&mut members.sam_ws).await,
        CampaignPageRefusal::CreatorStays
    );
    ready_everyone(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotCreator
    );

    common::send(&mut members.sam_ws, &ClientMessage::Start).await;
    let (_, assigned) = recv_hello(&mut members.sam_ws).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    assert_eq!(
        assigned
            .iter()
            .map(|(_, holder)| holder)
            .collect::<Vec<_>>(),
        [members.tal, members.sam],
        "Roland and Daisy seated, each held as before"
    );
}

/// Tal hands the creator's role to Sam, and both sockets read the page that
/// names Sam its creator.
async fn hand_over_the_role_to_sam(members: &mut TwoMembers) {
    common::send(
        &mut members.tal_ws,
        &ClientMessage::HandOverCreator { to: members.sam },
    )
    .await;
    let _ = recv_page(&mut members.tal_ws).await;
    let (_, view, _) = recv_page(&mut members.sam_ws).await;
    assert_eq!(view.membership.creator, members.sam);
}

/// The new creator is the creator everywhere: after a restart, and to Delete,
/// which the room the handover happened in refuses Tal and allows Sam.
#[tokio::test]
async fn the_new_creator_stays_creator_across_a_restart_and_may_delete_the_campaign() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    hand_over_the_role_to_sam(&mut members).await;
    assert_eq!(
        after_a_restart(&members).await.membership.creator,
        members.sam
    );

    assert_eq!(
        delete_as(members.addr, &members.campaign_id, Some(TEST_ACCOUNT)).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        delete_as(members.addr, &members.campaign_id, Some(OTHER_ACCOUNT)).await,
        StatusCode::NO_CONTENT
    );
}
