//! Ordering the seating and moving the lead: the creator's commands, which
//! every member sees live, and which a forged command from another member
//! can't make.

use cards::impls::{agnes_baker, daisy_walker, roland_banks};
use protocol::lobby::{Direction, LobbyRefusal};

use super::{
    daisy_roland_agnes, lead, move_in_seating, recv_lobby, recv_refusal, seating, set_lead,
    tal_and_sam, TwoMembers,
};
use crate::common;

/// Tal and Sam's lobby of the mock scenario, with [`daisy_roland_agnes`]
/// picked.
async fn three_picked() -> TwoMembers {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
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
    } = three_picked().await;

    move_in_seating(&mut tal_ws, &agnes_baker::CODE, Direction::Earlier).await;
    let (_, view, _) = recv_lobby(&mut sam_ws).await;
    assert_eq!(
        seating(&view),
        [
            (daisy_walker::CODE, sam),
            (agnes_baker::CODE, tal),
            (roland_banks::CODE, tal)
        ]
    );
    assert_eq!(
        lead(&view),
        Some(daisy_walker::CODE),
        "the lead stays with Daisy"
    );
    let _ = recv_lobby(&mut tal_ws).await;

    set_lead(&mut tal_ws, &roland_banks::CODE).await;
    let (_, view, _) = recv_lobby(&mut sam_ws).await;
    assert_eq!(lead(&view), Some(roland_banks::CODE));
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
    } = three_picked().await;

    move_in_seating(&mut sam_ws, &daisy_walker::CODE, Direction::Later).await;
    assert_eq!(recv_refusal(&mut sam_ws).await, LobbyRefusal::NotCreator);
    set_lead(&mut sam_ws, &daisy_walker::CODE).await;
    assert_eq!(recv_refusal(&mut sam_ws).await, LobbyRefusal::NotCreator);

    // Tal's next command is applied after Sam's refused ones, so a change
    // either of them made would reach Sam's socket before this one does.
    set_lead(&mut tal_ws, &agnes_baker::CODE).await;
    let (_, view, _) = recv_lobby(&mut sam_ws).await;
    assert_eq!(
        seating(&view),
        [
            (daisy_walker::CODE, sam),
            (roland_banks::CODE, tal),
            (agnes_baker::CODE, tal)
        ],
        "Sam's refused move changed nothing"
    );
    assert_eq!(lead(&view), Some(agnes_baker::CODE));
}

#[tokio::test]
async fn a_restart_keeps_the_seating_and_lead_the_creator_set() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        campaign_id,
        pool,
        ..
    } = three_picked().await;
    move_in_seating(&mut tal_ws, &daisy_walker::CODE, Direction::Later).await;
    let _ = recv_lobby(&mut tal_ws).await;
    let _ = recv_lobby(&mut sam_ws).await;
    set_lead(&mut tal_ws, &agnes_baker::CODE).await;
    let _ = recv_lobby(&mut tal_ws).await;
    let _ = recv_lobby(&mut sam_ws).await;

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server(pool).await;
    let mut ws = common::connect(restarted, &campaign_id).await;
    let (_, view, _) = recv_lobby(&mut ws).await;
    assert_eq!(
        seating(&view),
        [
            (roland_banks::CODE, tal),
            (daisy_walker::CODE, sam),
            (agnes_baker::CODE, tal)
        ]
    );
    assert_eq!(lead(&view), Some(agnes_baker::CODE));
}
