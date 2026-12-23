//! The lobby: `POST /campaigns` stores a campaign in its lobby, and every
//! signed-in account that opens its link becomes a member. Two accounts over
//! real HTTP and WebSocket, as the spec's server seam describes.
//!
//! The helpers, fixtures and card codes the lobby's tests share live here;
//! each lobby command's tests get a file of their own.

mod abandon;
mod adding;
pub(crate) use adding::sam_adds_wendy;
mod begin;
mod deck_update;
mod delete;
mod end_campaign;
mod import;
mod leave;
mod members;
mod not_updated;
mod notes;
mod offers;
pub(crate) use offers::{answered_by, decline_every_offer};
mod picks;
mod ready;
mod reassign;
mod seating;
mod sitting_out;
mod start;

use std::net::SocketAddr;

use card_dsl::card_data::CardCode;
use cards::impls::{agnes_baker, daisy_walker, roland_banks};
use game_core::action::{InputResponse, PlayerAction};
use game_core::card_registry::CardRegistry;
use game_core::engine::Registries;
use game_core::state::investigator::InvestigatorId;
use game_core::state::CampaignRecord;
use game_core::test_support;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::deck_update::UpdateAnswer;
use protocol::lobby::{Direction, LobbyRefusal, LobbyView, Pick};
use protocol::{
    AccountId, Assignment, CampaignEntryState, ClientMessage, LogPosition, Refusal, ServerMessage,
    UnresumableCause, CLOSE_UNRESUMABLE,
};
use reqwest::StatusCode;
use scenarios::campaign::Campaign;
use scenarios::night_of_the_zealot;
use serde_json::Value;
use sqlx::SqlitePool;

use crate::common::arkham_build::{starter, starter_of, FakeArkhamBuild};
use crate::common::finishing;
use crate::common::{self, Client, OTHER_ACCOUNT, TEST_ACCOUNT, TEST_CAMPAIGN, TEST_SCENARIO_ID};
use crate::your_games;

/// Create a campaign of the mock scenario over HTTP, signed in as the account
/// named `name`; return its id.
pub(crate) async fn create_lobby(addr: SocketAddr, name: &str) -> String {
    create_lobby_of(addr, name, &TEST_CAMPAIGN).await
}

/// Create a campaign of `campaign` over HTTP, signed in as the account named
/// `name`; return its id.
pub(crate) async fn create_lobby_of(addr: SocketAddr, name: &str, campaign: &Campaign) -> String {
    let cookie = common::sign_in_over_http(addr, name).await;
    let response = common::send_with_cookie(
        common::http()
            .post(format!("http://{addr}/campaigns"))
            .header("content-type", "application/json")
            .body(format!(r#"{{"campaign":"{}"}}"#, campaign.id)),
        Some(&cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response.text().await.expect("a body");
    let json: Value = serde_json::from_str(&body).expect("a JSON body");
    json["campaign_id"]
        .as_str()
        .expect("campaign_id is a string")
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

/// The next frame on `ws`, which must be a `CampaignPage`: its `you`, view
/// and newly-joined flag.
pub(crate) async fn recv_page(ws: &mut Client) -> (AccountId, CampaignPageView, bool) {
    match common::recv_within(ws).await {
        ServerMessage::CampaignPage {
            build,
            you,
            view,
            joined,
        } => {
            assert_eq!(
                build,
                protocol::build_id(),
                "the CampaignPage names the build"
            );
            (you, view, joined)
        }
        other => panic!("expected a CampaignPage, got {other:?}"),
    }
}

/// Every pick's holder marks it ready, then Tal presses Begin campaign, and
/// both sockets are sent the campaign page. Returns the view Sam's socket was
/// sent.
pub(crate) async fn begin_seen_by_both(members: &mut TwoMembers) -> CampaignPageView {
    ready_everyone(members).await;
    common::send(&mut members.tal_ws, &ClientMessage::BeginCampaign).await;
    let _ = recv_page(&mut members.tal_ws).await;
    recv_page(&mut members.sam_ws).await.1
}

/// `command` is sent on the socket of `members` that `by_tal` names, Tal's
/// or Sam's, and both sockets read the page it brings. Returns the view the
/// other socket was sent.
pub(crate) async fn page_seen_by_both(
    members: &mut TwoMembers,
    by_tal: bool,
    command: impl AsyncFnOnce(&mut Client),
) -> CampaignPageView {
    let (ws, other) = if by_tal {
        (&mut members.tal_ws, &mut members.sam_ws)
    } else {
        (&mut members.sam_ws, &mut members.tal_ws)
    };
    command(ws).await;
    let _ = recv_page(ws).await;
    recv_page(other).await.1
}

/// The scenario `view`'s campaign plays next.
pub(crate) fn next_scenario(view: &CampaignPageView) -> &str {
    let next = view.next().expect("the campaign hasn't ended");
    next.scenario.as_str()
}

/// The page as a new connection of Tal's reads it.
pub(crate) async fn page_now(members: &TwoMembers) -> CampaignPageView {
    let mut ws = common::connect(members.addr, &members.campaign_id).await;
    recv_page(&mut ws).await.1
}

/// The page a new socket of Tal's is sent by a server started afresh, with
/// the finishing scenario's registries, on the database of `members`: what
/// was stored. Returns that socket too.
pub(crate) async fn after_a_restart(members: &TwoMembers) -> (CampaignPageView, Client) {
    let restarted =
        common::spawn_server_on(members.pool.clone(), finishing::finishing_registries()).await;
    let mut ws = common::connect(restarted, &members.campaign_id).await;
    let (_, view, _) = recv_page(&mut ws).await;
    (view, ws)
}

/// One investigator's row of a campaign page, as a test compares it: who
/// they are, who holds them, and whether they sit out and are ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) investigator: CardCode,
    pub(crate) holder: AccountId,
    pub(crate) sitting_out: bool,
    pub(crate) ready: bool,
}

impl Row {
    /// `investigator`, held by `holder`, playing and unready.
    pub(crate) fn of(investigator: CardCode, holder: AccountId) -> Self {
        Self {
            investigator,
            holder,
            sitting_out: false,
            ready: false,
        }
    }

    /// The same row, marked ready.
    pub(crate) fn marked_ready(self) -> Self {
        Self {
            ready: true,
            ..self
        }
    }

    /// The same row, sitting out.
    pub(crate) fn sat_out(self) -> Self {
        Self {
            sitting_out: true,
            ..self
        }
    }
}

/// Each investigator of `view`'s row, in seating order.
pub(crate) fn rows(view: &CampaignPageView) -> Vec<Row> {
    view.investigators
        .iter()
        .map(|seated| Row {
            investigator: seated.investigator.clone(),
            holder: seated.holder,
            sitting_out: seated.sitting_out,
            ready: seated.ready,
        })
        .collect()
}

/// Every investigator's holder, Tal or Sam, marks them ready from their own
/// socket, in the lobby or on the campaign page, and both sockets read the
/// `Lobby` or `CampaignPage` each mark brings. One sitting out isn't marked:
/// only those playing are. Who holds whom is read from the database, so a caller
/// needs no view of the lobby or the page.
pub(crate) async fn ready_everyone(members: &mut TwoMembers) {
    let held: Vec<(String, i64)> = sqlx::query_as(
        "SELECT investigator, holder FROM campaign_investigators \
         WHERE campaign_id = ? AND sitting_out = 0 ORDER BY position",
    )
    .bind(&members.campaign_id)
    .fetch_all(&members.pool)
    .await
    .expect("read the campaign's investigators");
    for (investigator, holder) in held {
        let (ws, other) = if AccountId(holder) == members.tal {
            (&mut members.tal_ws, &mut members.sam_ws)
        } else if AccountId(holder) == members.sam {
            (&mut members.sam_ws, &mut members.tal_ws)
        } else {
            panic!("{investigator} is held by neither Tal nor Sam");
        };
        set_ready(ws, &CardCode::new(investigator), true).await;
        let _ = common::recv_within(ws).await;
        let _ = common::recv_within(other).await;
    }
}

/// Send a `SetReady` of `investigator` on `ws`, marking them ready or taking
/// the mark back.
pub(crate) async fn set_ready(ws: &mut Client, investigator: &CardCode, ready: bool) {
    common::send(
        ws,
        &ClientMessage::SetReady {
            investigator: investigator.clone(),
            ready,
        },
    )
    .await;
}

/// The members a view lists, by display name, in the order it lists them.
pub(crate) fn member_names(view: &LobbyView) -> Vec<&str> {
    view.membership
        .members
        .iter()
        .map(|member| member.display_name.as_str())
        .collect()
}

/// Tal's lobby, open on Tal's socket and on Sam's, which joined it. Both
/// sockets have read every `Lobby` sent so far.
pub(crate) struct TwoMembers {
    pub(crate) tal: AccountId,
    pub(crate) sam: AccountId,
    pub(crate) tal_ws: Client,
    pub(crate) sam_ws: Client,
    /// The id the campaign's link names.
    pub(crate) campaign_id: String,
    pub(crate) pool: SqlitePool,
    /// The server's address.
    pub(crate) addr: SocketAddr,
    /// The fake arkham.build the server fetches decks from.
    pub(crate) arkham_build: FakeArkhamBuild,
}

/// The mock card registry with the core set's weakness pool, so Begin
/// campaign can deal every pick its random basic weakness.
const MOCK_CARDS_WITH_A_POOL: CardRegistry =
    test_support::TEST_REGISTRY.with_weakness_pool(cards::weakness_pool::weakness_pool);

/// The mock registries, but with [`MOCK_CARDS_WITH_A_POOL`].
const MOCK_REGISTRIES: Registries = Registries {
    cards: &MOCK_CARDS_WITH_A_POOL,
    ..common::REGISTRIES
};

/// [`TwoMembers`] in a lobby of [`TEST_CAMPAIGN`], served the mock
/// registries with the core weakness pool.
pub(crate) async fn tal_and_sam() -> TwoMembers {
    tal_and_sam_at(MOCK_REGISTRIES, &TEST_CAMPAIGN).await
}

/// [`TwoMembers`] in a lobby of `campaign`, served `registries`.
pub(crate) async fn tal_and_sam_at(registries: Registries, campaign: &Campaign) -> TwoMembers {
    let pool = common::memory_pool().await;
    let tal = common::test_account(&pool).await;
    let sam = common::add_account(&pool, OTHER_ACCOUNT).await;
    let arkham_build = FakeArkhamBuild::serve().await;
    let addr = common::spawn_server_importing(pool.clone(), registries, arkham_build.base()).await;
    let campaign_id = create_lobby_of(addr, TEST_ACCOUNT, campaign).await;
    let mut tal_ws = common::connect(addr, &campaign_id).await;
    let _ = recv_lobby(&mut tal_ws).await;
    let mut sam_ws = common::connect_as(addr, &campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_lobby(&mut sam_ws).await;
    let _ = recv_lobby(&mut tal_ws).await;
    TwoMembers {
        tal,
        sam,
        tal_ws,
        sam_ws,
        campaign_id,
        pool,
        addr,
        arkham_build,
    }
}

/// Sam's Daisy, then Tal's Roland and Agnes, every `Lobby` read on both
/// sockets: Daisy leads, since she was picked first. Returns the last view.
pub(crate) async fn daisy_roland_agnes(members: &mut TwoMembers) -> LobbyView {
    pick_seen_by_both(
        &mut members.sam_ws,
        &mut members.tal_ws,
        &daisy_walker::CODE,
    )
    .await;
    pick_seen_by_both(
        &mut members.tal_ws,
        &mut members.sam_ws,
        &roland_banks::CODE,
    )
    .await;
    pick_seen_by_both(&mut members.tal_ws, &mut members.sam_ws, &agnes_baker::CODE).await
}

/// Tal and Sam's lobby of Night of the Zealot, whose first scenario is The
/// Gathering, served `registries`.
pub(crate) async fn tal_and_sam_at_the_gathering(registries: Registries) -> TwoMembers {
    tal_and_sam_at(registries, &night_of_the_zealot::CAMPAIGN).await
}

/// The production card registry with an empty weakness pool, so no random
/// basic weakness can be drawn.
const NO_WEAKNESS_POOL: CardRegistry = cards::REGISTRY.with_weakness_pool(|| &[]);

/// The production registries, but with [`NO_WEAKNESS_POOL`].
pub(crate) fn no_random_weakness() -> Registries {
    Registries {
        cards: &NO_WEAKNESS_POOL,
        ..server::REGISTRIES
    }
}

/// A third account, which opens the campaign's link only after Start.
pub(crate) const JO: &str = "Jo";

/// Tal and Sam's game of The Gathering, begun and started from Sam's Daisy
/// and Tal's Roland and Agnes, with each socket's `Hello` read.
pub(crate) async fn started_by_tal_and_sam() -> TwoMembers {
    let mut members = tal_and_sam_at_the_gathering(server::REGISTRIES).await;
    daisy_roland_agnes(&mut members).await;
    begin_seen_by_both(&mut members).await;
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

/// Whether the account named `name`'s "Your campaigns" listing has the
/// campaign `campaign_id`.
pub(crate) async fn listed_for(addr: SocketAddr, campaign_id: &str, name: &str) -> bool {
    your_games::listing_for(addr, name)
        .await
        .iter()
        .any(|entry| entry.campaign_id.as_str() == campaign_id)
}

/// `DELETE /campaigns/{campaign_id}` at `addr`, signed in as the account named
/// `name`, or signed out with `None`.
pub(crate) async fn delete_as(
    addr: SocketAddr,
    campaign_id: &str,
    name: Option<&str>,
) -> StatusCode {
    let cookie = match name {
        Some(name) => Some(common::sign_in_over_http(addr, name).await),
        None => None,
    };
    common::send_with_cookie(
        common::http().delete(format!("http://{addr}/campaigns/{campaign_id}")),
        cookie.as_deref(),
    )
    .await
    .status()
}

/// What every campaign this build can't read comes to, at `addr`: it is
/// listed under Can't resume as stored by an older version, its link is
/// closed as unresumable, and its creator deletes it.
pub(crate) async fn assert_unresumable_and_deletable(addr: SocketAddr, campaign_id: &str) {
    let listing = your_games::listing_for(addr, OTHER_ACCOUNT).await;
    let [entry] = listing.as_slice() else {
        panic!("one campaign, got {listing:?}");
    };
    let CampaignEntryState::Unresumable { summary, .. } = &entry.state else {
        panic!("listed as unresumable, got {:?}", entry.state);
    };
    assert_eq!(summary.reason, UnresumableCause::Version);

    let mut ws = common::connect(addr, campaign_id).await;
    common::assert_closed_with(&mut ws, CLOSE_UNRESUMABLE).await;

    assert_eq!(
        delete_as(addr, campaign_id, Some(TEST_ACCOUNT)).await,
        StatusCode::NO_CONTENT
    );
    assert!(your_games::listing_for(addr, OTHER_ACCOUNT)
        .await
        .is_empty());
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

/// The starter deck `id`, edited by `edit`: how every variant a test serves
/// is made.
pub(crate) fn edited(id: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let mut deck = starter(id);
    edit(&mut deck);
    deck
}

/// Serve `deck` as the arkham.build deck `id`'s only version; return its link.
pub(crate) fn serve_deck(members: &TwoMembers, id: &str, deck: Value) -> String {
    members.arkham_build.history(id, vec![deck]);
    deck_link(id)
}

/// The one pick of `view`.
pub(crate) fn only_pick(view: &LobbyView) -> &Pick {
    let [pick] = view.picks.as_slice() else {
        panic!("one pick: {:?}", view.picks);
    };
    pick
}

/// Store `record` as the campaign `campaign_id`'s, in place of the one Begin
/// campaign wrote.
pub(crate) async fn store_record(pool: &SqlitePool, campaign_id: &str, record: &CampaignRecord) {
    let json = serde_json::to_string(record).expect("a record serializes");
    store_record_json(pool, campaign_id, &json).await;
}

/// Store `json` as the campaign `campaign_id`'s record, in place of the one
/// Begin campaign wrote.
pub(crate) async fn store_record_json(pool: &SqlitePool, campaign_id: &str, json: &str) {
    let edited = sqlx::query("UPDATE campaigns SET record = ? WHERE campaign_id = ?")
        .bind(json)
        .bind(campaign_id)
        .execute(pool)
        .await
        .expect("store the record");
    assert_eq!(edited.rows_affected(), 1);
}

/// The campaign record the campaign `campaign_id` stores.
pub(crate) async fn stored_record(pool: &SqlitePool, campaign_id: &str) -> CampaignRecord {
    let (record,): (String,) = sqlx::query_as("SELECT record FROM campaigns WHERE campaign_id = ?")
        .bind(campaign_id)
        .fetch_one(pool)
        .await
        .expect("the campaign is stored");
    serde_json::from_str(&record).expect("the stored record parses")
}

/// Pick `investigator` on `ws`: send an `Import` of the link to their starter
/// deck into the box that picks a new investigator.
async fn pick(ws: &mut Client, investigator: &CardCode) {
    import(ws, &deck_link(starter_of(investigator)), None).await;
}

/// [`pick`] `investigator` on `ws`, and read the `Lobby` it brings to both
/// sockets. Returns the view the other socket was sent.
pub(crate) async fn pick_seen_by_both(
    ws: &mut Client,
    other: &mut Client,
    investigator: &CardCode,
) -> LobbyView {
    pick(ws, investigator).await;
    let _ = recv_lobby(ws).await;
    recv_lobby(other).await.1
}

/// The arkham.build link to the deck `id`, as a player copies it from the
/// address bar.
pub(crate) fn deck_link(id: &str) -> String {
    format!("https://arkham.build/deck/view/{id}")
}

/// Send an `Import` of `pasted` on `ws`, into the replace box of the sender's
/// pick of `replaces`, or into the box that picks a new investigator.
pub(crate) async fn import(ws: &mut Client, pasted: &str, replaces: Option<&CardCode>) {
    common::send(
        ws,
        &ClientMessage::Import {
            pasted: pasted.to_string(),
            replaces: replaces.cloned(),
        },
    )
    .await;
}

/// Send an `Import` of `pasted` that picks a new investigator on `ws`, and read
/// the `Lobby` it brings to both sockets. Returns the view the other socket
/// was sent.
pub(crate) async fn import_seen_by_both(
    ws: &mut Client,
    other: &mut Client,
    pasted: &str,
) -> LobbyView {
    import(ws, pasted, None).await;
    let _ = recv_lobby(ws).await;
    recv_lobby(other).await.1
}

/// Send a `MoveInSeating` of `investigator` on `ws`.
async fn move_in_seating(ws: &mut Client, investigator: &CardCode, direction: Direction) {
    common::send(
        ws,
        &ClientMessage::MoveInSeating {
            investigator: investigator.clone(),
            direction,
        },
    )
    .await;
}

/// Send a `SetLead` of `investigator` on `ws`.
async fn set_lead(ws: &mut Client, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::SetLead {
            investigator: investigator.clone(),
        },
    )
    .await;
}

/// Send a `SitOut` of `investigator` on `ws`.
pub(crate) async fn sit_out(ws: &mut Client, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::SitOut {
            investigator: investigator.clone(),
        },
    )
    .await;
}

/// Send a `ReturnToPlay` of `investigator` on `ws`.
pub(crate) async fn return_to_play(ws: &mut Client, investigator: &CardCode) {
    common::send(
        ws,
        &ClientMessage::ReturnToPlay {
            investigator: investigator.clone(),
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

/// The next frame on `ws`, which must refuse a campaign page command, a deck
/// update's in its own answer: its reason.
pub(crate) async fn recv_page_refusal(ws: &mut Client) -> CampaignPageRefusal {
    match common::recv_within(ws).await {
        ServerMessage::CampaignPageRefused { reason }
        | ServerMessage::DeckUpdate {
            answer: UpdateAnswer::Refused(reason),
            ..
        } => reason,
        other => panic!("expected a page command's refusal, got {other:?}"),
    }
}

/// A lobby's picks as `(investigator, account)`, in the order they were
/// made.
fn picks(view: &LobbyView) -> Vec<(CardCode, AccountId)> {
    view.picks
        .iter()
        .map(|pick| (pick.investigator.clone(), pick.account))
        .collect()
}

/// A page's investigators as `(investigator, holder)`, in seating order.
fn seating(view: &CampaignPageView) -> Vec<(CardCode, AccountId)> {
    view.investigators
        .iter()
        .map(|seated| (seated.investigator.clone(), seated.holder))
        .collect()
}

#[tokio::test]
async fn opening_the_link_makes_the_second_account_a_member_and_both_see_it() {
    let pool = common::memory_pool().await;
    let tester = common::test_account(&pool).await;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool).await;
    let campaign_id = create_lobby(addr, TEST_ACCOUNT).await;

    let mut tester_ws = common::connect(addr, &campaign_id).await;
    let (you, view, joined) = recv_lobby(&mut tester_ws).await;
    assert_eq!(you, tester);
    assert_eq!(
        view.membership.creator, tester,
        "the account that created it"
    );
    assert_eq!(
        member_names(&view),
        [TEST_ACCOUNT],
        "the creator is a member"
    );
    assert!(!joined, "creating the game made the creator a member");
    assert!(view.picks.is_empty());

    let mut other_ws = common::connect_as(addr, &campaign_id, OTHER_ACCOUNT).await;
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
    let campaign_id = create_lobby(addr, TEST_ACCOUNT).await;

    let mut first = common::connect_as(addr, &campaign_id, OTHER_ACCOUNT).await;
    let (_, _, joined) = recv_lobby(&mut first).await;
    assert!(joined);
    drop(first);

    let mut second = common::connect_as(addr, &campaign_id, OTHER_ACCOUNT).await;
    let (_, view, joined) = recv_lobby(&mut second).await;
    assert!(!joined, "the account was already a member");
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
}

#[tokio::test]
async fn opening_the_link_of_a_started_campaign_makes_the_account_a_member() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-started").await.campaign_id;
    let other = common::add_account(&pool, OTHER_ACCOUNT).await;
    let addr = common::spawn_server(pool.clone()).await;

    let mut other_ws = common::connect_as(addr, campaign.as_str(), OTHER_ACCOUNT).await;
    assert!(
        matches!(
            common::recv_within(&mut other_ws).await,
            ServerMessage::Hello { .. }
        ),
        "a started game opens on its board"
    );

    let members = server::campaign::members_of(&pool, &campaign)
        .await
        .expect("read the members");
    assert!(members.contains(&other), "{members:?}");
}

/// A lobby has no prompt, so a client answering one has a bug.
#[tokio::test]
async fn an_answer_sent_to_a_lobby_is_refused_as_not_started() {
    let pool = common::memory_pool().await;
    let addr = common::spawn_server(pool).await;
    let campaign_id = create_lobby(addr, TEST_ACCOUNT).await;
    let mut ws = common::connect(addr, &campaign_id).await;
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
    let campaign_id = create_lobby(addr, TEST_ACCOUNT).await;
    let mut other_ws = common::connect_as(addr, &campaign_id, OTHER_ACCOUNT).await;
    let _ = recv_lobby(&mut other_ws).await;

    // A fresh server with empty rooms over the same database.
    let restarted = common::spawn_server(pool).await;
    let mut tester_ws = common::connect(restarted, &campaign_id).await;
    let (_, view, _) = recv_lobby(&mut tester_ws).await;
    assert_eq!(member_names(&view), [TEST_ACCOUNT, OTHER_ACCOUNT]);
    assert_eq!(view.scenario_id.as_str(), TEST_SCENARIO_ID);
}
