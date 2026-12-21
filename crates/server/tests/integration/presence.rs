//! Presence: which accounts have a live connection to a started game. Every
//! connection is told whenever an account comes online or goes offline, and a
//! `Hello` says who is online when it is sent.

use std::collections::BTreeSet;
use std::time::Duration;

use futures_util::StreamExt as _;
use game_core::state::investigator::InvestigatorId;
use protocol::{AccountId, ClientMessage, LogPosition, ServerMessage};
use tokio::time::{self, Instant};

use crate::common::{self, Client, OTHER_ACCOUNT};
use crate::lobby::{
    assert_still_open, begin_seen_by_both, daisy_roland_agnes, keep_opening_hand,
    keep_opening_hand_at, started_by_tal_and_sam, tal_and_sam_at_the_gathering,
};
use crate::ws::SHORT_SILENCE;

/// The next frame on `ws`, which must be a `Presence`: the accounts online.
async fn recv_presence(ws: &mut Client) -> BTreeSet<AccountId> {
    match common::recv_within(ws).await {
        ServerMessage::Presence(online) => online,
        other => panic!("expected a Presence, got {other:?}"),
    }
}

/// The next frame on `ws`, which must be a `Hello`: the accounts it names
/// online.
async fn recv_hello_online(ws: &mut Client) -> BTreeSet<AccountId> {
    match common::recv_within(ws).await {
        ServerMessage::Hello { online, .. } => online,
        other => panic!("expected a Hello, got {other:?}"),
    }
}

/// The next frame on `ws` that must be an `Applied`: the investigator it
/// names as answering.
async fn recv_applied_by(ws: &mut Client) -> InvestigatorId {
    match common::recv_within(ws).await {
        ServerMessage::Applied(applied) => applied.by,
        other => panic!("expected an Applied, got {other:?}"),
    }
}

/// Close `ws` from the client's side and read it to its end, so the server
/// has finished with the connection by the time this returns.
async fn close_and_drain(mut ws: Client) {
    ws.close(None).await.expect("send a close frame");
    while let Some(Ok(_)) = ws.next().await {}
}

/// The next `Presence` on `ws`, skipping any other frame, while pinging often
/// enough that a server closing silent sockets after [`SHORT_SILENCE`] keeps
/// `ws` open.
async fn next_presence_pinging(ws: &mut Client) -> BTreeSet<AccountId> {
    let read = async {
        let mut next_ping = Instant::now();
        loop {
            if Instant::now() >= next_ping {
                common::send(ws, &ClientMessage::Ping).await;
                next_ping = Instant::now() + SHORT_SILENCE / 3;
            }
            // A `Pong` or the `Members` are skipped, as is a read that waits
            // past the next ping.
            if let Ok(ServerMessage::Presence(online)) =
                time::timeout_at(next_ping, common::recv(ws)).await
            {
                return online;
            }
        }
    };
    time::timeout(Duration::from_secs(5), read)
        .await
        .expect("a Presence within 5 s")
}

#[tokio::test]
async fn the_first_hello_after_start_names_the_accounts_connected_to_the_campaign_page_online() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::Start).await;

    let both = BTreeSet::from([members.tal, members.sam]);
    assert_eq!(recv_hello_online(&mut members.tal_ws).await, both);
    assert_eq!(recv_hello_online(&mut members.sam_ws).await, both);
}

#[tokio::test]
async fn when_sams_only_socket_closes_tal_is_sent_presence_without_sam() {
    let members = started_by_tal_and_sam().await;
    let mut tal_ws = members.tal_ws;

    close_and_drain(members.sam_ws).await;

    assert_eq!(
        recv_presence(&mut tal_ws).await,
        BTreeSet::from([members.tal])
    );
}

#[tokio::test]
async fn when_sams_socket_goes_silent_tal_is_sent_presence_without_sam() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-silent-sam").await.campaign_id;
    let tal = common::test_account(&pool).await;
    let sam = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr =
        common::spawn_server_with(pool, |state| state.with_silence_timeout(SHORT_SILENCE)).await;
    let mut tal_ws = common::connect(addr, campaign.as_str()).await;
    let _ = common::recv_within(&mut tal_ws).await;
    common::send(&mut tal_ws, &ClientMessage::Ping).await;

    // Sam's socket reads nothing and sends nothing.
    let _sam_ws = common::connect_as(addr, campaign.as_str(), OTHER_ACCOUNT).await;

    assert_eq!(
        next_presence_pinging(&mut tal_ws).await,
        BTreeSet::from([tal, sam])
    );
    assert_eq!(
        next_presence_pinging(&mut tal_ws).await,
        BTreeSet::from([tal])
    );
}

#[tokio::test]
async fn sam_with_two_sockets_stays_online_when_one_closes() {
    let mut members = started_by_tal_and_sam().await;
    let mut sam_again = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_hello_online(&mut sam_again).await;

    close_and_drain(sam_again).await;

    // No `Presence` reached Tal ahead of the `Pong`.
    assert_still_open(&mut members.tal_ws).await;
}

#[tokio::test]
async fn when_sam_reconnects_tal_is_sent_presence_with_sam_and_sams_hello_names_both_online() {
    let members = started_by_tal_and_sam().await;
    let mut tal_ws = members.tal_ws;
    close_and_drain(members.sam_ws).await;
    let _ = recv_presence(&mut tal_ws).await;

    let mut sam_ws = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;

    let both = BTreeSet::from([members.tal, members.sam]);
    assert_eq!(recv_presence(&mut tal_ws).await, both);
    assert_eq!(recv_hello_online(&mut sam_ws).await, both);
}

#[tokio::test]
async fn with_sam_offline_tals_answer_to_rolands_mulligan_is_applied_and_broadcast() {
    let mut members = started_by_tal_and_sam().await;
    // Daisy leads, so Sam answers her mulligan before Roland's is asked.
    common::send(&mut members.sam_ws, &keep_opening_hand(1)).await;
    assert_eq!(
        recv_applied_by(&mut members.tal_ws).await,
        InvestigatorId(1)
    );
    let _ = recv_applied_by(&mut members.sam_ws).await;
    let mut tal_ws = members.tal_ws;
    close_and_drain(members.sam_ws).await;
    let _ = recv_presence(&mut tal_ws).await;
    // A second socket of Tal's, which sends nothing: an `Applied` reaching it
    // was broadcast, not replied.
    let mut observer = common::connect(members.addr, &members.campaign_id).await;
    let _ = recv_hello_online(&mut observer).await;

    // Roland is investigator 2, Tal's.
    common::send(&mut tal_ws, &keep_opening_hand_at(2, LogPosition(1))).await;

    assert_eq!(recv_applied_by(&mut tal_ws).await, InvestigatorId(2));
    assert_eq!(recv_applied_by(&mut observer).await, InvestigatorId(2));
}
