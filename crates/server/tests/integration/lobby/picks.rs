//! Picking investigators by importing their decks, and giving picks up: every
//! member sees each change live, and a refused command is answered to its
//! sender alone.

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};
use protocol::lobby::LobbyRefusal;
use protocol::ClientMessage;

use super::{pick, pick_seen_by_both, picks, recv_lobby, recv_refusal, tal_and_sam, TwoMembers};
use crate::common::{self, Client};

/// Send a `GiveUp` of `investigator` on `ws`.
async fn give_up(ws: &mut Client, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::GiveUp {
            investigator: investigator.clone(),
        },
    )
    .await;
}

#[tokio::test]
async fn sams_pick_reaches_tals_socket() {
    let TwoMembers {
        sam,
        mut tal_ws,
        mut sam_ws,
        ..
    } = tal_and_sam().await;

    pick(&mut sam_ws, &daisy_walker::CODE).await;

    let (_, view, joined) = recv_lobby(&mut tal_ws).await;
    assert_eq!(picks(&view), [(daisy_walker::CODE, sam)], "Daisy is Sam's");
    assert!(!joined);
    let (_, view, _) = recv_lobby(&mut sam_ws).await;
    assert_eq!(picks(&view), [(daisy_walker::CODE, sam)]);
}

#[tokio::test]
async fn a_pick_of_an_investigator_already_held_is_refused_to_its_sender_alone() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        ..
    } = tal_and_sam().await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &roland_banks::CODE).await;

    pick(&mut sam_ws, &roland_banks::CODE).await;
    assert_eq!(
        recv_refusal(&mut sam_ws).await,
        LobbyRefusal::Taken {
            investigator: roland_banks::CODE,
            by: tal,
        }
    );

    // Sam's next command is applied after the refused one, so a refusal sent
    // to Tal would reach Tal's socket before this change does.
    pick(&mut sam_ws, &daisy_walker::CODE).await;
    let (_, view, _) = recv_lobby(&mut tal_ws).await;
    assert_eq!(
        picks(&view),
        [(roland_banks::CODE, tal), (daisy_walker::CODE, sam)],
        "the refused import changed nothing"
    );
}

#[tokio::test]
async fn a_fifth_pick_is_refused() {
    let TwoMembers {
        mut tal_ws,
        mut sam_ws,
        ..
    } = tal_and_sam().await;
    for investigator in [
        roland_banks::CODE,
        daisy_walker::CODE,
        skids_otoole::CODE,
        agnes_baker::CODE,
    ] {
        pick_seen_by_both(&mut tal_ws, &mut sam_ws, &investigator).await;
    }

    pick(&mut sam_ws, &wendy_adams::CODE).await;
    assert_eq!(recv_refusal(&mut sam_ws).await, LobbyRefusal::LobbyFull);
}

#[tokio::test]
async fn giving_up_a_pick_closes_the_gap() {
    let TwoMembers {
        tal,
        mut tal_ws,
        mut sam_ws,
        ..
    } = tal_and_sam().await;
    pick_seen_by_both(&mut sam_ws, &mut tal_ws, &daisy_walker::CODE).await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &roland_banks::CODE).await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &agnes_baker::CODE).await;

    give_up(&mut sam_ws, &daisy_walker::CODE).await;

    let (_, view, _) = recv_lobby(&mut tal_ws).await;
    assert_eq!(
        picks(&view),
        [(roland_banks::CODE, tal), (agnes_baker::CODE, tal)]
    );
}

#[tokio::test]
async fn giving_up_another_members_pick_is_refused() {
    let TwoMembers {
        mut tal_ws,
        mut sam_ws,
        ..
    } = tal_and_sam().await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &roland_banks::CODE).await;

    give_up(&mut sam_ws, &roland_banks::CODE).await;
    assert_eq!(
        recv_refusal(&mut sam_ws).await,
        LobbyRefusal::NotYourPick {
            investigator: roland_banks::CODE,
        }
    );
}

#[tokio::test]
async fn a_restart_mid_lobby_keeps_the_picks_in_order() {
    let TwoMembers {
        tal,
        sam,
        mut tal_ws,
        mut sam_ws,
        campaign_id,
        pool,
        ..
    } = tal_and_sam().await;
    pick_seen_by_both(&mut sam_ws, &mut tal_ws, &daisy_walker::CODE).await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &roland_banks::CODE).await;
    pick_seen_by_both(&mut tal_ws, &mut sam_ws, &agnes_baker::CODE).await;
    // Daisy's give-up shifts Roland and Agnes up a place, so the stored
    // positions are ones a command rewrote.
    give_up(&mut sam_ws, &daisy_walker::CODE).await;
    let _ = recv_lobby(&mut sam_ws).await;
    let _ = recv_lobby(&mut tal_ws).await;
    pick_seen_by_both(&mut sam_ws, &mut tal_ws, &wendy_adams::CODE).await;

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server(pool).await;
    let mut ws = common::connect(restarted, &campaign_id).await;
    let (_, view, _) = recv_lobby(&mut ws).await;
    assert_eq!(
        picks(&view),
        [
            (roland_banks::CODE, tal),
            (agnes_baker::CODE, tal),
            (wendy_adams::CODE, sam)
        ]
    );
}
