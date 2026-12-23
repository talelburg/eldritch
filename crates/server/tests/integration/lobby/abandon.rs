//! Abandoning a game: the creator deletes the campaign's unfinished game, one
//! being played or one this build can't resume, and the campaign goes back to
//! its page with its record as it was before that game started.
//!
//! Tal's Roland and Sam's Daisy play the finishing campaign. A game is
//! made unresumable by storing it in a format version no build writes, then
//! starting the server afresh.

use cards::impls::{daisy_walker, roland_banks};
use game_core::scenario::ScenarioId;
use game_core::state::investigator::InvestigatorId;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::{
    AbandonRefusal, AccountId, CampaignEntryState, ClientMessage, GameId, ServerMessage,
    UnresumableCause, UnresumableSummary, CLOSE_UNRESUMABLE,
};

use crate::common::finishing::{self, FINISHING_CAMPAIGN, FINISHING_SCENARIO_ID};
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT};
use crate::lobby::end_campaign::every_page_command;
use crate::lobby::{
    next_scenario, page_now, recv_hello, recv_page, recv_page_refusal, store_record_json,
    stored_record, TwoMembers, JO,
};
use crate::scenario_result;
use crate::your_games;

/// Tal and Sam's finishing scenario, just started: the mulligan waits. Both
/// sockets have read their `Hello`.
async fn started() -> TwoMembers {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::start(&mut members).await;
    members
}

/// The id of the campaign's current game.
async fn current_game(members: &TwoMembers) -> GameId {
    common::current_game(&members.pool, &members.campaign_id)
        .await
        .expect("a game is current")
}

/// Start the server afresh on `members`' database after storing their game as
/// one the build `"older-build"` created in a format this one doesn't know.
/// Tal's and Sam's sockets aren't connected to it yet.
async fn make_unresumable(members: &mut TwoMembers) {
    let game_id = current_game(members).await;
    common::set_format_version(&members.pool, game_id.as_str(), 99).await;
    sqlx::query("UPDATE games SET created_build = 'older-build' WHERE game_id = ?")
        .bind(game_id.as_str())
        .execute(&members.pool)
        .await
        .expect("set the build it was created on");
    members.addr =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
}

/// [`started`], then made unresumable ([`make_unresumable`]), with both sockets connected again and each
/// having read the page. Returns Tal's view of it too.
async fn unresumable() -> (TwoMembers, CampaignPageView) {
    let mut members = started().await;
    make_unresumable(&mut members).await;
    members.tal_ws = common::connect(members.addr, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut members.tal_ws).await;
    members.sam_ws = common::connect_as(members.addr, &members.campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_page(&mut members.sam_ws).await;
    (members, view)
}

/// The next frame on `ws`, which must be a `GameAbandoned`: who abandoned
/// which scenario.
async fn recv_abandoned(ws: &mut Client) -> (AccountId, String) {
    match common::recv_within(ws).await {
        ServerMessage::GameAbandoned { by, scenario_id } => (by, scenario_id.as_str().to_owned()),
        other => panic!("expected a GameAbandoned, got {other:?}"),
    }
}

/// Tal abandons the game, and each socket is sent that, then the campaign
/// page. Returns the abandoned scenario's id and the view Sam's was sent.
pub(crate) async fn abandon_seen_by_both(members: &mut TwoMembers) -> (String, CampaignPageView) {
    common::send(&mut members.tal_ws, &ClientMessage::AbandonGame).await;
    let tals = recv_abandoned(&mut members.tal_ws).await;
    let _ = recv_page(&mut members.tal_ws).await;
    let sams = recv_abandoned(&mut members.sam_ws).await;
    let (_, view, _) = recv_page(&mut members.sam_ws).await;
    assert_eq!(tals, sams);
    assert_eq!(tals.0, members.tal, "Tal abandoned it");
    (tals.1, view)
}

/// Send an abandon on `ws` and read its refusal.
async fn abandon_refused(ws: &mut Client) -> AbandonRefusal {
    common::send(ws, &ClientMessage::AbandonGame).await;
    match common::recv_within(ws).await {
        ServerMessage::AbandonRefused { reason } => reason,
        other => panic!("expected an AbandonRefused, got {other:?}"),
    }
}

/// Tal presses Start with no new ready mark, and both sockets are sent the
/// board.
async fn start_again(members: &mut TwoMembers) {
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let _ = recv_hello(&mut members.sam_ws).await;
}

#[tokio::test]
async fn abandoning_a_game_being_played_puts_everyone_on_the_page_and_start_works_at_once() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let before = stored_record(&members.pool, &members.campaign_id).await;
    let _ = scenario_result::start(&mut members).await;
    let abandoned = current_game(&members).await;

    let (scenario, view) = abandon_seen_by_both(&mut members).await;

    assert_eq!(scenario, FINISHING_SCENARIO_ID);
    assert_eq!(next_scenario(&view), FINISHING_SCENARIO_ID);
    assert_eq!(view.unresumable, None);
    assert!(
        view.investigators
            .iter()
            .all(|seated| seated.ready && seated.is_used()),
        "ready marks are kept, and a Start used them: {:?}",
        view.investigators
    );
    assert_eq!(
        stored_record(&members.pool, &members.campaign_id).await,
        before
    );
    assert_eq!(
        common::stored_rows(&members.pool, abandoned.as_str()).await,
        (0, 0)
    );

    start_again(&mut members).await;
    assert_ne!(current_game(&members).await, abandoned);
}

/// The game has a logged answer to delete.
#[tokio::test]
async fn an_investigator_reassigned_during_the_abandoned_game_stays_with_their_new_holder() {
    let mut members = started().await;
    let sam = members.sam;
    common::send(
        &mut members.tal_ws,
        &ClientMessage::Reassign {
            investigator: InvestigatorId(1),
            to: sam,
        },
    )
    .await;
    let _ = common::recv_within(&mut members.tal_ws).await;
    let _ = common::recv_within(&mut members.sam_ws).await;
    common::send(&mut members.sam_ws, &crate::lobby::keep_opening_hand(1)).await;
    let _ = common::recv_within(&mut members.tal_ws).await;
    let _ = common::recv_within(&mut members.sam_ws).await;
    let game_id = current_game(&members).await;
    assert_eq!(
        common::stored_rows(&members.pool, game_id.as_str()).await,
        (1, 1),
        "the game and its one answer"
    );

    let (_, view) = abandon_seen_by_both(&mut members).await;

    assert_eq!(
        common::stored_rows(&members.pool, game_id.as_str()).await,
        (0, 0)
    );

    let holders: Vec<_> = view
        .investigators
        .iter()
        .map(|seated| (seated.investigator.clone(), seated.holder))
        .collect();
    assert_eq!(
        holders,
        [(roland_banks::CODE, sam), (daisy_walker::CODE, sam)]
    );
}

#[tokio::test]
async fn an_unresumable_game_opens_the_page_with_the_notice_and_start_works_after_the_abandon() {
    let (mut members, view) = unresumable().await;

    let summary = UnresumableSummary {
        reason: UnresumableCause::Version,
        logged_answers: 0,
        created_build: Some("older-build".to_owned()),
        server_build: protocol::build_id().to_owned(),
    };
    assert_eq!(view.unresumable, Some(summary.clone()));
    let listing = your_games::listing_for(members.addr, TEST_ACCOUNT).await;
    assert_eq!(
        listing[0].state,
        CampaignEntryState::Unresumable {
            scenario: Some(ScenarioId::new(FINISHING_SCENARIO_ID)),
            summary
        },
        "the listing's entry says the same"
    );

    let (scenario, view) = abandon_seen_by_both(&mut members).await;
    assert_eq!(scenario, FINISHING_SCENARIO_ID);
    assert_eq!(view.unresumable, None);
    start_again(&mut members).await;
}

#[tokio::test]
async fn another_members_abandon_is_refused_and_deletes_nothing() {
    let mut members = started().await;
    let game_id = current_game(&members).await;
    assert_eq!(
        abandon_refused(&mut members.sam_ws).await,
        AbandonRefusal::NotCreator
    );
    assert_eq!(current_game(&members).await, game_id);

    let (mut members, _) = unresumable().await;
    let game_id = current_game(&members).await;
    assert_eq!(
        abandon_refused(&mut members.sam_ws).await,
        AbandonRefusal::NotCreator
    );
    assert_eq!(
        common::stored_rows(&members.pool, game_id.as_str()).await.0,
        1
    );
    assert!(page_now(&members).await.unresumable.is_some());
}

#[tokio::test]
async fn a_finished_game_cannot_be_abandoned() {
    let mut members = scenario_result::begun_of(&FINISHING_CAMPAIGN).await;
    let _ = scenario_result::finish(&mut members).await;
    let finished = scenario_result::last_game(&members.pool, &members.campaign_id).await;

    assert_eq!(
        abandon_refused(&mut members.tal_ws).await,
        AbandonRefusal::NoUnfinishedGame
    );

    let (games, actions) = common::stored_rows(&members.pool, &finished).await;
    assert!(games == 1 && actions > 0, "the finished game is kept");
    assert!(page_now(&members).await.so_far.last_finished().is_some());
}

#[tokio::test]
async fn every_page_command_is_refused_while_the_game_is_unresumable() {
    let (mut members, _) = unresumable().await;
    let sam = members.sam;
    for ws in [&mut members.tal_ws, &mut members.sam_ws] {
        for command in every_page_command(sam) {
            common::send(ws, &command).await;
            assert_eq!(
                recv_page_refusal(ws).await,
                CampaignPageRefusal::Started,
                "{command:?}"
            );
        }
    }
}

#[tokio::test]
async fn opening_an_unresumable_games_link_for_the_first_time_makes_a_member() {
    let (mut members, _) = unresumable().await;
    common::add_account(&members.pool, JO).await;

    let mut jo_ws = common::connect_as(members.addr, &members.campaign_id, JO).await;

    let (jo, view, joined) = recv_page(&mut jo_ws).await;
    assert!(joined);
    assert!(view.membership.is_member(jo));
    assert!(view.unresumable.is_some());
    let (_, seen_by_tal, _) = recv_page(&mut members.tal_ws).await;
    assert!(seen_by_tal.membership.is_member(jo));
}

/// Abandoning would delete a game a rollback recovers and leave the campaign
/// as stuck as it was, so the link closes as it does for any campaign this
/// build can't read.
#[tokio::test]
async fn an_unresumable_game_of_a_campaign_with_an_unreadable_record_is_closed_and_kept() {
    let mut members = started().await;
    let game_id = current_game(&members).await;
    store_record_json(&members.pool, &members.campaign_id, "not JSON").await;
    make_unresumable(&mut members).await;
    common::add_account(&members.pool, JO).await;

    let mut ws = common::connect_as(members.addr, &members.campaign_id, JO).await;
    common::assert_closed_with(&mut ws, CLOSE_UNRESUMABLE).await;

    assert_eq!(current_game(&members).await, game_id);
    assert!(
        your_games::listing_for(members.addr, JO).await.is_empty(),
        "the link made nobody a member"
    );
}

/// The game still loads, since nothing about playing it reads the record, but
/// it can't be abandoned onto a page that can't be read.
#[tokio::test]
async fn a_working_game_whose_campaign_record_is_unreadable_loads_and_refuses_the_abandon() {
    let mut members = started().await;
    let game_id = current_game(&members).await;
    store_record_json(&members.pool, &members.campaign_id, "not JSON").await;
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let _ = recv_hello(&mut ws).await;

    for ws in [&mut ws, &mut members.tal_ws] {
        assert_eq!(
            abandon_refused(ws).await,
            AbandonRefusal::CampaignUnreadable
        );
    }

    assert_eq!(current_game(&members).await, game_id);
}

/// The database refuses to delete the game's row, after the campaign has let
/// go of it in the same transaction.
#[tokio::test]
async fn an_abandon_that_cannot_be_stored_changes_nothing_and_can_be_tried_again() {
    let mut members = started().await;
    let game_id = current_game(&members).await;
    sqlx::query(
        "CREATE TRIGGER keep_games BEFORE DELETE ON games \
         BEGIN SELECT RAISE(ABORT, 'kept'); END",
    )
    .execute(&members.pool)
    .await
    .expect("create the trigger");

    assert_eq!(
        abandon_refused(&mut members.tal_ws).await,
        AbandonRefusal::Failed
    );
    assert_eq!(current_game(&members).await, game_id);

    sqlx::query("DROP TRIGGER keep_games")
        .execute(&members.pool)
        .await
        .expect("drop the trigger");
    let _ = abandon_seen_by_both(&mut members).await;
}
