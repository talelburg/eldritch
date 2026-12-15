//! The lobby: `POST /games` without a roster stores a lobby, and every
//! signed-in account that opens its link becomes a member. Two accounts over
//! real HTTP and WebSocket, as the spec's server seam describes.
//!
//! The helpers, fixtures and card codes the lobby's tests share live here;
//! each lobby command's tests get a file of their own.

mod delete;
mod leave;
mod picks;
mod reassign;
mod seating;
mod start;
mod weakness;

use std::net::SocketAddr;

use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::Registries;
use game_core::state::investigator::InvestigatorId;
use game_core::state::CardCode;
use protocol::lobby::{Direction, LobbyRefusal, LobbyView};
use protocol::{AccountId, Assignment, ClientMessage, GameId, LogPosition, Refusal, ServerMessage};
use scenarios::the_gathering::ID as GATHERING;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT, TEST_SCENARIO_ID};
use crate::your_games;

/// Create a lobby of the mock scenario over HTTP, signed in as the account
/// named `name`; return its game id.
pub(crate) async fn create_lobby(addr: SocketAddr, name: &str) -> String {
    create_lobby_of(addr, name, TEST_SCENARIO_ID).await
}

/// Create a lobby of `scenario_id` over HTTP, signed in as the account named
/// `name`; return its game id.
pub(crate) async fn create_lobby_of(addr: SocketAddr, name: &str, scenario_id: &str) -> String {
    let cookie = common::sign_in_over_http(addr, name).await;
    let response = common::send_with_cookie(
        common::http()
            .post(format!("http://{addr}/games"))
            .header("content-type", "application/json")
            .body(format!(r#"{{"scenario_id":"{scenario_id}"}}"#)),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), reqwest::StatusCode::CREATED);
    let body = response.text().await.expect("a body");
    let json: Value = serde_json::from_str(&body).expect("a JSON body");
    json["game_id"]
        .as_str()
        .expect("game_id is a string")
        .to_string()
}

/// The next frame on `ws`, which must be a `Lobby`: its `you`, view and
/// newly-joined flag.
pub(crate) async fn recv_lobby(ws: &mut Client) -> (AccountId, LobbyView, bool) {
    match common::recv_within(ws).await {
        ServerMessage::Lobby {
            build,
            you,
            view,
            joined,
        } => {
            assert_eq!(build, protocol::build_id(), "the Lobby names the build");
            (you, view, joined)
        }
        other => panic!("expected a Lobby, got {other:?}"),
    }
}

/// The members a view lists, by display name, in the order it lists them.
pub(crate) fn member_names(view: &LobbyView) -> Vec<&str> {
    view.members
        .iter()
        .map(|member| member.display_name.as_str())
        .collect()
}

/// Roland Banks 01001.
pub(crate) const ROLAND: &str = roland_banks::CODE;
/// Daisy Walker 01002.
pub(crate) const DAISY: &str = daisy_walker::CODE;
/// "Skids" O'Toole 01003.
const SKIDS: &str = skids_otoole::CODE;
/// Agnes Baker 01004.
pub(crate) const AGNES: &str = agnes_baker::CODE;
/// Wendy Adams 01005.
const WENDY: &str = wendy_adams::CODE;

/// Tal's lobby, open on Tal's socket and on Sam's, which joined it. Both
/// sockets have read every `Lobby` sent so far.
pub(crate) struct TwoMembers {
    pub(crate) tal: AccountId,
    pub(crate) sam: AccountId,
    pub(crate) tal_ws: Client,
    pub(crate) sam_ws: Client,
    pub(crate) game_id: String,
    pub(crate) pool: SqlitePool,
    /// The server's address.
    pub(crate) addr: SocketAddr,
}

/// [`TwoMembers`] in a lobby of the mock scenario, served the mock registries.
pub(crate) async fn tal_and_sam() -> TwoMembers {
    tal_and_sam_at(common::REGISTRIES, TEST_SCENARIO_ID).await
}

/// [`TwoMembers`] in a lobby of `scenario_id`, served `registries`.
pub(crate) async fn tal_and_sam_at(registries: Registries, scenario_id: &str) -> TwoMembers {
    let pool = common::memory_pool().await;
    let tal = common::test_account(&pool).await;
    let sam = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server_on(pool.clone(), registries).await;
    let game_id = create_lobby_of(addr, TEST_ACCOUNT, scenario_id).await;
    let mut tal_ws = common::connect(addr, &game_id).await;
    let _ = recv_lobby(&mut tal_ws).await;
    let mut sam_ws = common::connect_as(addr, &game_id, OTHER_ACCOUNT).await;
    let _ = recv_lobby(&mut sam_ws).await;
    let _ = recv_lobby(&mut tal_ws).await;
    TwoMembers {
        tal,
        sam,
        tal_ws,
        sam_ws,
        game_id,
        pool,
        addr,
    }
}

/// Sam's Daisy, then Tal's Roland and Agnes, every `Lobby` read on both
/// sockets: Daisy leads, since she was picked first. Returns the last view.
pub(crate) async fn daisy_roland_agnes(members: &mut TwoMembers) -> LobbyView {
    take_seen_by_both(&mut members.sam_ws, &mut members.tal_ws, DAISY).await;
    take_seen_by_both(&mut members.tal_ws, &mut members.sam_ws, ROLAND).await;
    take_seen_by_both(&mut members.tal_ws, &mut members.sam_ws, AGNES).await
}

/// Tal and Sam's lobby of The Gathering, served `registries`.
pub(crate) async fn tal_and_sam_at_the_gathering(registries: Registries) -> TwoMembers {
    tal_and_sam_at(registries, GATHERING).await
}

/// A third account, which opens the game's link only after Start.
pub(crate) const JO: &str = "Jo";

/// Tal and Sam's game of The Gathering, started from Sam's Daisy and Tal's
/// Roland and Agnes, with each socket's `Hello` read.
pub(crate) async fn started_by_tal_and_sam() -> TwoMembers {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    common::send(&mut members.tal_ws, &ClientMessage::Start).await;
    let _ = recv_hello(&mut members.tal_ws).await;
    let _ = recv_hello(&mut members.sam_ws).await;
    members
}

/// The next frame on `ws`, which must be a `Hello`: its `you` and assignment.
pub(crate) async fn recv_hello(ws: &mut Client) -> (AccountId, Assignment) {
    match common::recv_within(ws).await {
        ServerMessage::Hello { you, assigned, .. } => (you, assigned),
        other => panic!("expected a Hello, got {other:?}"),
    }
}

/// Keep the opening hand of `investigator`, answering the mulligan prompt at
/// the start of the log.
pub(crate) fn keep_opening_hand(investigator: u32) -> ClientMessage {
    keep_opening_hand_at(investigator, LogPosition(0))
}

/// Keep the opening hand of `investigator`, answering the mulligan prompt at
/// `prompt`: a later investigator's mulligan is asked once the earlier ones
/// are answered.
pub(crate) fn keep_opening_hand_at(investigator: u32, prompt: LogPosition) -> ClientMessage {
    ClientMessage::Submit {
        prompt,
        action: PlayerAction::ResolveInput {
            investigator: InvestigatorId(investigator),
            response: InputResponse::PickMultiple { selected: vec![] },
        },
    }
}

/// Whether the account named `name`'s "Your games" listing has the game
/// `game_id`.
pub(crate) async fn listed_for(addr: SocketAddr, game_id: &str, name: &str) -> bool {
    your_games::listing_for(addr, name)
        .await
        .iter()
        .any(|entry| entry.game_id.as_str() == game_id)
}

/// `ws` is still open and served: a `Ping` is answered with a `Pong`, and
/// nothing reached it first.
pub(crate) async fn assert_still_open(ws: &mut Client) {
    common::send(ws, &ClientMessage::Ping).await;
    match common::recv_within(ws).await {
        ServerMessage::Pong => {}
        other => panic!("expected a Pong, got {other:?}"),
    }
}

/// Send a `Take` of `investigator` on `ws`.
async fn take(ws: &mut Client, investigator: &str) {
    common::send(
        ws,
        &ClientMessage::Take {
            investigator: CardCode::new(investigator),
        },
    )
    .await;
}

/// Send a `Take` of `investigator` on `ws`, and read the `Lobby` it brings to
/// both sockets. Returns the view the other socket was sent.
pub(crate) async fn take_seen_by_both(
    ws: &mut Client,
    other: &mut Client,
    investigator: &str,
) -> LobbyView {
    take(ws, investigator).await;
    let _ = recv_lobby(ws).await;
    recv_lobby(other).await.1
}

/// Send a `MoveInSeating` of `investigator` on `ws`.
async fn move_in_seating(ws: &mut Client, investigator: &str, direction: Direction) {
    common::send(
        ws,
        &ClientMessage::MoveInSeating {
            investigator: CardCode::new(investigator),
            direction,
        },
    )
    .await;
}

/// Send a `SetLead` of `investigator` on `ws`.
async fn set_lead(ws: &mut Client, investigator: &str) {
    common::send(
        ws,
        &ClientMessage::SetLead {
            investigator: CardCode::new(investigator),
        },
    )
    .await;
}

/// The next frame on `ws`, which must be a `LobbyRefused`: its reason.
async fn recv_refusal(ws: &mut Client) -> LobbyRefusal {
    match common::recv_within(ws).await {
        ServerMessage::LobbyRefused { reason } => reason,
        other => panic!("expected a LobbyRefused, got {other:?}"),
    }
}

/// A view's picks as `(investigator, account)`, in seating order.
fn seating(view: &LobbyView) -> Vec<(&str, AccountId)> {
    view.picks
        .iter()
        .map(|pick| (pick.investigator.as_str(), pick.account))
        .collect()
}

/// The lead a view names, by card code.
fn lead(view: &LobbyView) -> Option<&str> {
    view.lead.as_ref().map(CardCode::as_str)
}

#[tokio::test]
async fn opening_the_link_makes_the_second_account_a_member_and_both_see_it() {
    let pool = common::memory_pool().await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool).await;
    let game_id = create_lobby(addr, TEST_ACCOUNT).await;

    let mut tester_ws = common::connect(addr, &game_id).await;
    let (you, view, joined) = recv_lobby(&mut tester_ws).await;
    assert_eq!(you, tester);
    assert_eq!(view.creator, tester, "the account that created it");
    assert_eq!(
        member_names(&view),
        [TEST_ACCOUNT],
        "the creator is a member"
    );
    assert!(!joined, "creating the game made the creator a member");
    assert!(view.picks.is_empty() && view.lead.is_none());

    let mut other_ws = common::connect_as(addr, &game_id, OTHER_ACCOUNT).await;
    let (you, view, joined) = recv_lobby(&mut other_ws).await;
    assert_eq!(you, other);
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
    assert!(joined, "opening the link just made this account a member");

    let (you, view, joined) = recv_lobby(&mut tester_ws).await;
    assert_eq!(you, tester, "each connection is sent its own Lobby");
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
    assert!(!joined, "the join is someone else's");
}

#[tokio::test]
async fn opening_the_link_again_is_not_a_new_join() {
    let pool = common::memory_pool().await;
    common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool).await;
    let game_id = create_lobby(addr, TEST_ACCOUNT).await;

    let mut first = common::connect_as(addr, &game_id, OTHER_ACCOUNT).await;
    let (_, _, joined) = recv_lobby(&mut first).await;
    assert!(joined);
    drop(first);

    let mut second = common::connect_as(addr, &game_id, OTHER_ACCOUNT).await;
    let (_, view, joined) = recv_lobby(&mut second).await;
    assert!(!joined, "the account was already a member");
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
}

#[tokio::test]
async fn opening_the_link_of_a_started_game_makes_the_account_a_member() {
    let pool = common::memory_pool().await;
    common::create_game(&pool, "g-started").await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool.clone()).await;

    let mut other_ws = common::connect_as(addr, "g-started", OTHER_ACCOUNT).await;
    assert!(
        matches!(
            common::recv_within(&mut other_ws).await,
            ServerMessage::Hello { .. }
        ),
        "a started game opens on its board"
    );

    let members = server::lobby::members_of(&pool, &GameId::new("g-started"))
        .await
        .expect("read the members");
    assert!(members.contains(&other), "{members:?}");
}

/// A lobby has no prompt, so a client answering one has a bug.
#[tokio::test]
async fn an_answer_sent_to_a_lobby_is_refused_as_not_started() {
    let pool = common::memory_pool().await;
    let addr = common::spawn_server(pool).await;
    let game_id = create_lobby(addr, TEST_ACCOUNT).await;
    let mut ws = common::connect(addr, &game_id).await;
    let _ = recv_lobby(&mut ws).await;

    common::send(
        &mut ws,
        &ClientMessage::Submit {
            prompt: LogPosition(0),
            action: PlayerAction::ResolveInput {
                investigator: InvestigatorId(1),
                response: InputResponse::Confirm,
            },
        },
    )
    .await;

    match common::recv_within(&mut ws).await {
        ServerMessage::Rejected(Refusal::NotStarted) => {}
        other => panic!("expected a NotStarted refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn a_restart_mid_lobby_keeps_the_lobby_and_its_members() {
    let pool = common::memory_pool().await;
    common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool.clone()).await;
    let game_id = create_lobby(addr, TEST_ACCOUNT).await;
    let mut other_ws = common::connect_as(addr, &game_id, OTHER_ACCOUNT).await;
    let _ = recv_lobby(&mut other_ws).await;

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server(pool).await;
    let mut tester_ws = common::connect(restarted, &game_id).await;
    let (_, view, _) = recv_lobby(&mut tester_ws).await;
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
    assert_eq!(view.scenario_id.as_str(), TEST_SCENARIO_ID);
}
