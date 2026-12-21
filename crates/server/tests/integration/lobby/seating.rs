//! Ordering the seating and moving the lead on the campaign page: the
//! creator's commands, which every member sees live, and which a forged
//! command from another member can't make.

use cards::impls::{agnes_baker, daisy_walker, roland_banks};
use protocol::campaign_page::CampaignPageRefusal;
use protocol::lobby::Direction;

use super::{
    begin_seen_by_both, daisy_roland_agnes, move_in_seating, recv_page, recv_page_refusal, seating,
    set_lead, tal_and_sam, TwoMembers,
};
use crate::common;

/// Tal and Sam's campaign of the mock scenario, begun with
/// [`daisy_roland_agnes`] picked.
async fn begun_with_three() -> TwoMembers {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    members
}

#[tokio::test]
async fn tals_move_and_set_lead_reach_sams_socket() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        ..
    } = begun_with_three().await;

    move_in_seating(&mut tal_ws, &agnes_baker::CODE, Direction::Earlier).await;
    let (_, view, _) = recv_page(&mut sam_ws).await;
    assert_eq!(
        seating(&view),
        [
            (daisy_walker::CODE, sam),
            (agnes_baker::CODE, tal),
            (roland_banks::CODE, tal)
        ]
    );
    assert_eq!(
        view.lead,
        Some(daisy_walker::CODE),
        "the lead stays with Daisy"
    );
    let _ = recv_page(&mut tal_ws).await;

    set_lead(&mut tal_ws, &roland_banks::CODE).await;
    let (_, view, _) = recv_page(&mut sam_ws).await;
    assert_eq!(view.lead, Some(roland_banks::CODE));
    assert_eq!(
        seating(&view),
        [
            (daisy_walker::CODE, sam),
            (agnes_baker::CODE, tal),
            (roland_banks::CODE, tal)
        ],
        "starring a lead leaves the seating alone"
    );
}

#[tokio::test]
async fn sams_move_and_set_lead_are_refused() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        ..
    } = begun_with_three().await;

    move_in_seating(&mut sam_ws, &daisy_walker::CODE, Direction::Later).await;
    assert_eq!(
        recv_page_refusal(&mut sam_ws).await,
        CampaignPageRefusal::NotCreator
    );
    set_lead(&mut sam_ws, &daisy_walker::CODE).await;
    assert_eq!(
        recv_page_refusal(&mut sam_ws).await,
        CampaignPageRefusal::NotCreator
    );

    // Tal's next command is applied after Sam's refused ones, so a change
    // either of them made would reach Sam's socket before this one does.
    set_lead(&mut tal_ws, &agnes_baker::CODE).await;
    let (_, view, _) = recv_page(&mut sam_ws).await;
    assert_eq!(
        seating(&view),
        [
            (daisy_walker::CODE, sam),
            (roland_banks::CODE, tal),
            (agnes_baker::CODE, tal)
        ],
        "Sam's refused move changed nothing"
    );
    assert_eq!(view.lead, Some(agnes_baker::CODE));
}

#[tokio::test]
async fn a_restart_keeps_the_campaign_page_with_the_seating_and_lead_the_creator_set() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        campaign_id,
        pool,
        ..
    } = begun_with_three().await;
    move_in_seating(&mut tal_ws, &daisy_walker::CODE, Direction::Later).await;
    let _ = recv_page(&mut tal_ws).await;
    let _ = recv_page(&mut sam_ws).await;
    set_lead(&mut tal_ws, &agnes_baker::CODE).await;
    let _ = recv_page(&mut tal_ws).await;
    let _ = recv_page(&mut sam_ws).await;

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server(pool).await;
    let mut ws = common::connect(restarted, &campaign_id).await;
    let (_, view, _) = recv_page(&mut ws).await;
    assert_eq!(
        seating(&view),
        [
            (roland_banks::CODE, tal),
            (daisy_walker::CODE, sam),
            (agnes_baker::CODE, tal)
        ]
    );
    assert_eq!(view.lead, Some(agnes_baker::CODE));
}
