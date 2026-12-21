//! Ready marks: an investigator's holder marks them ready, or takes the mark
//! back, in the lobby and on the campaign page, and nobody else can. Begin
//! campaign waits for every pick to be ready, and Start for every
//! investigator, each refusal naming who isn't. An import into a pick's
//! replace box takes its mark back; seating and lead changes don't. The marks
//! are stored, so they survive a restart.

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, roland_banks};
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::lobby::{Direction, LobbyRefusal, LobbyView};
use protocol::ClientMessage;

use super::{
    begin_seen_by_both, daisy_roland_agnes, deck_link, import, move_in_seating, recv_hello,
    recv_lobby, recv_page, recv_page_refusal, recv_refusal, set_lead, set_ready, tal_and_sam,
    tal_and_sam_at_the_gathering, TwoMembers,
};
use crate::common;
use crate::common::arkham_build::starter_of;

/// Each pick's investigator with whether it is marked ready, in the order
/// picked.
fn pick_marks(view: &LobbyView) -> Vec<(CardCode, bool)> {
    view.picks
        .iter()
        .map(|pick| (pick.investigator.clone(), pick.ready))
        .collect()
}

/// Each investigator with whether they are marked ready, in seating order.
fn page_marks(view: &CampaignPageView) -> Vec<(CardCode, bool)> {
    view.investigators
        .iter()
        .map(|seated| (seated.investigator.clone(), seated.ready))
        .collect()
}

/// Sam's `ready` mark of Daisy, sent on Sam's socket, and the `Lobby` it
/// brings to both. Returns the view Tal's socket was sent.
async fn sam_marks_daisy_in_the_lobby(members: &mut TwoMembers, ready: bool) -> LobbyView {
    set_ready(&mut members.sam_ws, &daisy_walker::CODE, ready).await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    recv_lobby(&mut members.tal_ws).await.1
}

/// Sam's `ready` mark of Daisy on the campaign page, sent on Sam's socket, and
/// the `CampaignPage` it brings to both. Returns the view Tal's socket was
/// sent.
async fn sam_marks_daisy_on_the_page(members: &mut TwoMembers, ready: bool) -> CampaignPageView {
    set_ready(&mut members.sam_ws, &daisy_walker::CODE, ready).await;
    let _ = recv_page(&mut members.sam_ws).await;
    recv_page(&mut members.tal_ws).await.1
}

#[tokio::test]
async fn a_holder_marks_their_pick_ready_and_takes_the_mark_back_and_every_member_sees_it() {
    let mut members = tal_and_sam().await;
    let picked = daisy_roland_agnes(&mut members).await;
    assert!(
        picked.picks.iter().all(|pick| !pick.ready),
        "a pick is unready when imported"
    );

    let view = sam_marks_daisy_in_the_lobby(&mut members, true).await;
    assert_eq!(
        pick_marks(&view),
        [
            (daisy_walker::CODE, true),
            (roland_banks::CODE, false),
            (agnes_baker::CODE, false)
        ]
    );

    let view = sam_marks_daisy_in_the_lobby(&mut members, false).await;
    assert!(view.picks.iter().all(|pick| !pick.ready));
}

#[tokio::test]
async fn only_the_holder_may_mark_a_pick_ready() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;

    set_ready(&mut members.tal_ws, &daisy_walker::CODE, true).await;

    assert_eq!(
        recv_refusal(&mut members.tal_ws).await,
        LobbyRefusal::NotYourPick {
            investigator: daisy_walker::CODE
        }
    );
}

#[tokio::test]
async fn begin_campaign_waits_for_every_pick_to_be_ready_and_names_who_isnt() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;

    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;
    assert_eq!(
        recv_refusal(&mut members.tal_ws).await,
        LobbyRefusal::NotReady {
            investigators: vec![daisy_walker::CODE, roland_banks::CODE, agnes_baker::CODE]
        }
    );

    sam_marks_daisy_in_the_lobby(&mut members, true).await;
    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;
    assert_eq!(
        recv_refusal(&mut members.tal_ws).await,
        LobbyRefusal::NotReady {
            investigators: vec![roland_banks::CODE, agnes_baker::CODE]
        }
    );

    let view = begin_seen_by_both(&mut members).await;
    assert!(
        view.investigators.iter().all(|seated| seated.ready),
        "Begin campaign keeps the marks"
    );
}

/// The Gathering's starter decks are served, so Sam can import Daisy's again
/// into her replace box.
#[tokio::test]
async fn an_import_into_a_picks_replace_box_takes_its_mark_back() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    sam_marks_daisy_in_the_lobby(&mut members, true).await;

    import(
        &mut members.sam_ws,
        &deck_link(starter_of(&daisy_walker::CODE)),
        Some(&daisy_walker::CODE),
    )
    .await;
    let _ = recv_lobby(&mut members.sam_ws).await;
    let view = recv_lobby(&mut members.tal_ws).await.1;

    assert_eq!(pick_marks(&view)[0], (daisy_walker::CODE, false));
}

#[tokio::test]
async fn start_waits_for_everyone_to_be_ready_and_only_the_holder_may_mark_them() {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    let view = sam_marks_daisy_on_the_page(&mut members, false).await;
    assert_eq!(
        page_marks(&view),
        [
            (daisy_walker::CODE, false),
            (roland_banks::CODE, true),
            (agnes_baker::CODE, true)
        ]
    );

    set_ready(&mut members.tal_ws, &daisy_walker::CODE, true).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotHolder {
            investigator: daisy_walker::CODE
        }
    );
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    assert_eq!(
        recv_page_refusal(&mut members.tal_ws).await,
        CampaignPageRefusal::NotReady {
            investigators: vec![daisy_walker::CODE]
        }
    );

    sam_marks_daisy_on_the_page(&mut members, true).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
}

#[tokio::test]
async fn seating_and_lead_changes_keep_the_marks_and_a_restart_keeps_them_too() {
    let mut members = tal_and_sam().await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
    sam_marks_daisy_on_the_page(&mut members, false).await;
    let expected = [
        (roland_banks::CODE, true),
        (daisy_walker::CODE, false),
        (agnes_baker::CODE, true),
    ];

    move_in_seating(&mut members.tal_ws, &daisy_walker::CODE, Direction::Later).await;
    let _ = recv_page(&mut members.tal_ws).await;
    set_lead(&mut members.tal_ws, &agnes_baker::CODE).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    assert_eq!(page_marks(&view), expected);

    let restarted = common::spawn_server_on(members.pool.clone(), super::MOCK_REGISTRIES).await;
    let mut tal_ws = common::connect(restarted, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut tal_ws).await;
    assert_eq!(page_marks(&view), expected, "the marks are stored");
}
