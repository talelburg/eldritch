//! Shared helpers for server integration tests: the mock registries, an
//! in-memory pool, a temporary database file, a spawned server, and a websocket
//! client.
//!
//! Declared once, in the integration root, so a helper no test uses is flagged as dead code.

pub(crate) mod arkham_build;
pub(crate) mod finishing;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, future, iter};

use axum::body::{self, Body};
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::Router;
use card_dsl::card_data::CardCode;
use cards::impls::{amnesia, silver_twilight_acolyte};
use futures_util::{SinkExt as _, StreamExt as _};
use game_core::action::{InputResponse, PlayerAction, RosterEntry};
use game_core::creation::CreationInputs;
use game_core::engine::{EngineOutcome, Registries, SetupCx};
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{CampaignRecord, InvestigatorId};
use game_core::test_support;
use protocol::campaign_page::Start;
use protocol::membership::Membership;
use protocol::{AccountId, Assignment, CampaignId, ClientMessage, GameId, ServerMessage};
use reqwest::redirect::Policy;
use reqwest::{Client as HttpClient, RequestBuilder, Response};
use scenarios::campaign::Campaign;
use scenarios::night_of_the_zealot;
use serde::Serialize;
use server::accounts::{self, AccountsError};
use server::arkham_build::ArkhamBuild;
use server::auth;
use server::auth::provider::{
    AuthorizeFuture, ExchangeFuture, IdentityProvider, PendingSignIn, ProviderError, ReportedEmail,
};
use server::campaign::RECORD_FORMAT_VERSION;
use server::db::MIGRATOR;
use server::session::{ApplyError, GameSession, NewGame};
use server::{AppState, Campaigns};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;
use tokio::net::{TcpListener, TcpStream};
use tokio::time;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{error::Error, Message};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use tower::ServiceExt as _;
use url::Url;

pub(crate) const TEST_SCENARIO_ID: &str = "test-scenario";

fn setup_panics(_: &mut SetupCx) -> EngineOutcome {
    panic!("the probe's setup panics")
}

/// A scenario module whose setup panics, with the message "the probe's setup
/// panics": what a build that broke a scenario's setup serves. A test serves
/// it for a scenario id through a [`ScenarioRegistry`] of its own.
pub(crate) static SETUP_PANICS: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: setup_panics,
    resolution: |_, _| EngineOutcome::Done,
    layout: &[],
    map_cells: &[],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};

fn setup_rejects(_: &mut SetupCx) -> EngineOutcome {
    EngineOutcome::Rejected {
        reason: "the probe's setup rejects".into(),
    }
}

/// [`SETUP_PANICS`]'s twin, whose setup is rejected, with the reason "the
/// probe's setup rejects".
pub(crate) static SETUP_REJECTS: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: setup_rejects,
    resolution: |_, _| EngineOutcome::Done,
    layout: &[],
    map_cells: &[],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};

static TEST_MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    // An empty board: the creation inputs bring the investigators, the chaos bag
    // and the seed.
    setup: |_| EngineOutcome::Done,
    resolution: |_, _| EngineOutcome::Done,
    layout: &[],
    map_cells: &[],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == TEST_SCENARIO_ID).then_some(&TEST_MODULE)
}

/// The mock scenario registry + game-core's synthetic card registry: what
/// every test that creates a game hands the server.
pub(crate) const REGISTRIES: Registries = Registries {
    cards: &test_support::TEST_REGISTRY,
    scenarios: &ScenarioRegistry { module_for },
};

/// The production registries, but with two cards in the weakness pool:
/// Silver Twilight Acolyte 01102 and Amnesia 01096.
pub(crate) const TWO_WEAKNESSES: Registries = Registries {
    cards: &cards::REGISTRY.with_weakness_pool(|| {
        const POOL: &[CardCode] = &[silver_twilight_acolyte::CODE, amnesia::CODE];
        POOL
    }),
    ..server::REGISTRIES
};

/// A campaign of the mock scenario alone: every game a test stores directly is
/// under one, and a test creates one over HTTP by its id. Its bag is Night of
/// the Zealot's, so its record is a new Standard campaign's.
pub(crate) const TEST_CAMPAIGN: Campaign = Campaign {
    id: "test-campaign",
    name: "Test Campaign",
    standard_chaos_bag: night_of_the_zealot::CAMPAIGN.standard_chaos_bag,
    next_scenario: |_, _| Some(ScenarioId::new(TEST_SCENARIO_ID)),
};

/// The campaigns every test server serves: [`TEST_CAMPAIGN`], Night of the
/// Zealot for a test that plays The Gathering, and the
/// [finishing campaign](finishing::FINISHING_CAMPAIGN) for a test that finishes
/// a scenario, the [unending one](finishing::UNENDING_CAMPAIGN) for a test
/// that plays three, and the [killing one](finishing::KILLING_CAMPAIGN) for a
/// test after an ending that kills everyone.
pub(crate) const CAMPAIGNS: Campaigns = Campaigns(&[
    TEST_CAMPAIGN,
    night_of_the_zealot::CAMPAIGN,
    finishing::FINISHING_CAMPAIGN,
    finishing::UNENDING_CAMPAIGN,
    finishing::KILLING_CAMPAIGN,
]);

/// A one-investigator roster using the synthetic `TEST_INV` code.
pub(crate) fn roster() -> Vec<RosterEntry> {
    vec![test_support::roster_entry(test_support::TEST_INV, vec![])]
}

/// The assignment in which `account` holds every investigator `roster` seats.
pub(crate) fn assign_all(account: AccountId, roster: &[RosterEntry]) -> Assignment {
    Assignment::in_seating_order(iter::repeat_n(account, roster.len()))
}

/// What Start seats a game of the mock scenario with: [`roster`], led by its one
/// investigator, whom `account` holds.
pub(crate) fn solo_start(account: AccountId) -> Start {
    Start {
        scenario_id: ScenarioId::new(TEST_SCENARIO_ID),
        roster: roster(),
        lead: 0,
        assignment: assign_all(account, &roster()),
    }
}

/// The campaign record a first Start passes: a new Standard campaign's.
pub(crate) fn new_record() -> CampaignRecord {
    TEST_CAMPAIGN.new_standard_record()
}

/// A game a test stored as the current game of a campaign of its own.
pub(crate) struct Started {
    /// The campaign's id: its link, its room's and its socket's.
    pub(crate) campaign_id: CampaignId,
    /// The game's live session, at the mulligan prompt.
    pub(crate) session: GameSession,
}

/// The id [`store_game`] gives the campaign of the game `game_id`: never the
/// game's own id string, since a campaign id is not a game id (ADR 0026), so
/// server code that reads one for the other fails its test.
fn campaign_of(game_id: &str) -> CampaignId {
    CampaignId::new(format!("c-{game_id}"))
}

/// Create a game of the mock scenario with [`roster`], led by its one
/// investigator, created by the [`TEST_ACCOUNT`], who holds it, as the current
/// game of a campaign of its own, and return both at the mulligan prompt.
pub(crate) async fn create_game(pool: &SqlitePool, game_id: &str) -> Started {
    let creator = test_account(pool).await;
    start_game(pool, REGISTRIES, game_id, creator, solo_start(creator)).await
}

/// Seat `start` against `registries` as a game of a campaign `creator`
/// created, store it in a transaction of its own, and return it and its
/// campaign at the mulligan prompt: what the campaign page's Start does,
/// without a campaign page.
pub(crate) async fn start_game(
    pool: &SqlitePool,
    registries: Registries,
    game_id: &str,
    creator: AccountId,
    start: Start,
) -> Started {
    let new_game = GameSession::set_up(
        registries,
        GameId::new(game_id),
        start.clone(),
        new_record(),
    )
    .unwrap_or_else(|error| panic!("set up {game_id}: {error}"));
    store_game(pool, creator, &start, new_game).await
}

/// Store `new_game`, set up from `start`, as the current game of a
/// [`TEST_CAMPAIGN`] `creator` created, in a transaction of its own, and return
/// it and its campaign at the mulligan prompt. The campaign stores
/// [`new_record`], as every campaign with a game does, its id is
/// [`campaign_of`] the game's, and its investigators are `start`'s, in its
/// seating order, each held as `start`'s assignment says.
pub(crate) async fn store_game(
    pool: &SqlitePool,
    creator: AccountId,
    start: &Start,
    new_game: NewGame,
) -> Started {
    let game_id = new_game.game_id().as_str();
    let campaign_id = campaign_of(game_id);
    let mut tx = pool.begin().await.expect("begin a transaction");
    sqlx::query(
        "INSERT INTO campaigns (campaign_id, campaign, creator, created_at, record, record_format) \
         VALUES (?, ?, ?, 0, ?, ?)",
    )
    .bind(campaign_id.as_str())
    .bind(TEST_CAMPAIGN.id)
    .bind(creator.0)
    .bind(serde_json::to_string(&new_record()).expect("a record serializes"))
    .bind(RECORD_FORMAT_VERSION)
    .execute(&mut *tx)
    .await
    .expect("store the campaign");
    assert_eq!(
        start.assignment.iter().count(),
        start.roster.len(),
        "store_game: {game_id}'s Start gives every investigator a holder"
    );
    // The assignment lists its investigators in seating order, as the roster
    // does.
    for ((entry, (_, holder)), position) in start
        .roster
        .iter()
        .zip(start.assignment.iter())
        .zip(0_i64..)
    {
        // The roster entry's deck stands in for the decklist its member
        // imported.
        let mut decklist: BTreeMap<&str, u32> = BTreeMap::new();
        for code in &entry.deck {
            *decklist.entry(code.as_str()).or_default() += 1;
        }
        sqlx::query(
            "INSERT INTO campaign_investigators \
             (campaign_id, investigator, holder, position, decklist, deck_name) \
             VALUES (?, ?, ?, ?, ?, 'A test deck')",
        )
        .bind(campaign_id.as_str())
        .bind(entry.investigator.as_str())
        .bind(holder.0)
        .bind(position)
        .bind(serde_json::to_string(&decklist).expect("a decklist serializes"))
        .execute(&mut *tx)
        .await
        .expect("store the campaign's investigator");
    }
    new_game
        .store(&mut tx, &campaign_id)
        .await
        .expect("store the game");
    sqlx::query("UPDATE campaigns SET current_game = ? WHERE campaign_id = ?")
        .bind(game_id)
        .bind(campaign_id.as_str())
        .execute(&mut *tx)
        .await
        .expect("make it the campaign's current game");
    tx.commit().await.expect("commit the game");
    // Stored without a lobby, so no member row either: the first account to
    // open its link joins it.
    let session = new_game.into_session(
        pool.clone(),
        campaign_id.clone(),
        Membership::new(creator, Vec::new()),
    );
    Started {
        campaign_id,
        session,
    }
}

/// Answer `session`'s live prompt with `response`, as the [`TEST_ACCOUNT`] for
/// the game's first investigator.
pub(crate) async fn answer(
    pool: &SqlitePool,
    session: &mut GameSession,
    response: InputResponse,
) -> Result<(), ApplyError> {
    let tester = test_account(pool).await;
    let prompt = session.live().prompt();
    let action = PlayerAction::ResolveInput {
        investigator: InvestigatorId(1),
        response,
    };
    session.apply(tester, prompt, action).await.map(|_| ())
}

/// Keep the opening hand in a one-investigator game, which leaves it waiting
/// for its lead to start the scenario's setup.
pub(crate) async fn keep_hand(pool: &SqlitePool, session: &mut GameSession) {
    let keep = InputResponse::PickMultiple { selected: vec![] };
    answer(pool, session, keep)
        .await
        .expect("the mulligan is accepted");
}

/// Start the scenario's setup as the lead of a one-investigator game, which
/// runs it: the answer after the mulligan.
pub(crate) async fn start_setup(pool: &SqlitePool, session: &mut GameSession) {
    answer(pool, session, InputResponse::Confirm)
        .await
        .expect("the lead starts setup");
}

/// The creation inputs stored for the game `game_id`, for an input no board
/// shows.
pub(crate) async fn stored_inputs(pool: &SqlitePool, game_id: &str) -> CreationInputs {
    let (inputs,): (String,) = sqlx::query_as("SELECT inputs FROM games WHERE game_id = ?")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .expect("the game is stored");
    serde_json::from_str(&inputs).expect("the stored inputs parse")
}

/// The id of the campaign `campaign_id`'s current game, for a test that reads
/// the game Start created back as a restart would; `None` in its lobby.
pub(crate) async fn current_game(pool: &SqlitePool, campaign_id: &str) -> Option<GameId> {
    let (current_game,): (Option<String>,) =
        sqlx::query_as("SELECT current_game FROM campaigns WHERE campaign_id = ?")
            .bind(campaign_id)
            .fetch_one(pool)
            .await
            .expect("the campaign is stored");
    current_game.map(GameId::new)
}

/// Replace the stored creation inputs of `game_id` with `inputs`: how a test
/// stores a game whose inputs this build can't read.
pub(crate) async fn set_inputs(pool: &SqlitePool, game_id: &str, inputs: &str) {
    let edited = sqlx::query("UPDATE games SET inputs = ? WHERE game_id = ?")
        .bind(inputs)
        .bind(game_id)
        .execute(pool)
        .await
        .expect("edit the stored inputs");
    assert_eq!(edited.rows_affected(), 1, "one game's inputs are edited");
}

/// A migrated single-connection in-memory pool.
pub(crate) async fn memory_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory sqlite");
    MIGRATOR.run(&pool).await.expect("migrate");
    pool
}

/// A uniquely named `SQLite` file in the temp directory, for a test that needs
/// a database a second process can open. The file isn't created here, and it
/// is removed on drop with its WAL and shared-memory files.
pub(crate) struct TempDb {
    path: PathBuf,
}

impl TempDb {
    /// A fresh path whose name starts `eldritch-<label>-`. The counter keeps
    /// two tests started in the same nanosecond apart.
    pub(crate) fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after the epoch")
            .as_nanos();
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self {
            path: env::temp_dir().join(format!("eldritch-{label}-{nanos}-{n}.db")),
        }
    }

    /// The file's path.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The `sqlite:` URL that opens the file.
    pub(crate) fn url(&self) -> String {
        format!("sqlite:{}", self.path.display())
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.path.clone().into_os_string();
            path.push(suffix);
            let _ = fs::remove_file(path);
        }
    }
}

/// A committed client bundle, for a test whose request would otherwise fall
/// through to a missing one: the real `crates/web/dist/` is Trunk's output,
/// absent in CI and fresh checkouts.
pub(crate) const FIXTURE_DIST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dist");

/// The display name of the account [`spawn_server`] adds, which [`connect`]
/// signs in as.
pub(crate) const TEST_ACCOUNT: &str = "Tester";

/// The display name of a second account, beside the [`TEST_ACCOUNT`], for a
/// test of what an account holding no investigator may do.
pub(crate) const OTHER_ACCOUNT: &str = "Other";

/// The id of the [`TEST_ACCOUNT`] in `pool`, adding it first if it isn't
/// there: the creator a test's game is stored with, which a stored game's
/// `creator` column requires to exist.
pub(crate) async fn test_account(pool: &SqlitePool) -> AccountId {
    add_account(pool, TEST_ACCOUNT).await
}

/// The id of the account named `name` in `pool`'s allowlist, adding it first
/// if it isn't there, so a test that serves the same database twice can call
/// it twice. Call it before the pool is served.
pub(crate) async fn add_account(pool: &SqlitePool, name: &str) -> AccountId {
    let email = format!("{}@example.com", name.to_lowercase());
    match accounts::add(pool, name, &[email]).await {
        Ok(account) => account.id,
        Err(AccountsError::EmailTaken { .. }) => {
            accounts::list(pool)
                .await
                .expect("list the accounts")
                .into_iter()
                .find(|account| account.display_name == name)
                .unwrap_or_else(|| panic!("the account {name} was added"))
                .id
        }
        Err(error) => panic!("add the account {name}: {error}"),
    }
}

/// The server's router over `pool`, `registries` and the test [`CAMPAIGNS`],
/// with the dev sign-in `dev_auth` on or off.
pub(crate) fn dev_auth_app(pool: SqlitePool, registries: Registries, dev_auth: bool) -> Router {
    server::app(AppState::new(pool, registries, CAMPAIGNS).with_dev_auth(dev_auth))
}

/// Serve [`dev_auth_app`] over `pool` and the mock [`REGISTRIES`] on an
/// ephemeral loopback port; return its bound address.
pub(crate) async fn serve_dev_auth(pool: SqlitePool, dev_auth: bool) -> SocketAddr {
    serve(dev_auth_app(pool, REGISTRIES, dev_auth)).await
}

/// Serve `app` on an ephemeral loopback port; return its bound address.
async fn serve(app: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve");
    });
    addr
}

/// Spawn the server with the dev sign-in on and the [`TEST_ACCOUNT`] on its
/// allowlist; return its bound address.
pub(crate) async fn spawn_server(pool: SqlitePool) -> SocketAddr {
    test_account(&pool).await;
    serve_dev_auth(pool, true).await
}

/// [`spawn_server`], serving `registries` in place of the mock
/// [`REGISTRIES`]: how a test seats real investigators, or seats them against
/// a registry the engine refuses them under.
pub(crate) async fn spawn_server_on(pool: SqlitePool, registries: Registries) -> SocketAddr {
    test_account(&pool).await;
    serve(dev_auth_app(pool, registries, true)).await
}

/// [`spawn_server_on`], fetching decks from the fake arkham.build at
/// `arkham_build` in place of the real one.
pub(crate) async fn spawn_server_importing(
    pool: SqlitePool,
    registries: Registries,
    arkham_build: &Url,
) -> SocketAddr {
    test_account(&pool).await;
    let state = AppState::new(pool, registries, CAMPAIGNS)
        .with_dev_auth(true)
        .with_arkham_build(ArkhamBuild::with_base_url(arkham_build));
    serve(server::app(state)).await
}

/// [`spawn_server`], with its [`AppState`] passed through `configure` first:
/// how a test injects what production takes from a constant, such as a short
/// silence timeout.
pub(crate) async fn spawn_server_with(
    pool: SqlitePool,
    configure: impl FnOnce(AppState) -> AppState,
) -> SocketAddr {
    test_account(&pool).await;
    let state = AppState::new(pool, REGISTRIES, CAMPAIGNS).with_dev_auth(true);
    serve(server::app(configure(state))).await
}

/// An HTTP client that leaves redirects unfollowed, so a response's
/// `Set-Cookie` is read off the response that set it.
pub(crate) fn http() -> HttpClient {
    HttpClient::builder()
        .redirect(Policy::none())
        .build()
        .expect("build the HTTP client")
}

/// Send `request`, with `cookie` as its `Cookie` header if there is one.
pub(crate) async fn send_with_cookie(request: RequestBuilder, cookie: Option<&str>) -> Response {
    let request = match cookie {
        Some(cookie) => request.header(header::COOKIE, cookie),
        None => request,
    };
    request.send().await.expect("the server answers")
}

/// `GET /auth/me` at `addr`, with `cookie` if there is one.
pub(crate) async fn me(addr: SocketAddr, cookie: Option<&str>) -> Response {
    send_with_cookie(http().get(format!("http://{addr}/auth/me")), cookie).await
}

/// Each account the dev picker page offers: its id and its name.
pub(crate) fn picker_entries(page: &str) -> Vec<(String, String)> {
    const BUTTON: &str = r#"<button name="account_id" value=""#;
    page.split(BUTTON)
        .skip(1)
        .map(|rest| {
            let (id, rest) = rest.split_once("\">").expect("a button's value");
            let (name, _) = rest.split_once("</button>").expect("a button's label");
            (id.to_string(), name.to_string())
        })
        .collect()
}

/// The `name=value` pair of the session cookie a response sets.
pub(crate) fn session_cookie(headers: &HeaderMap) -> String {
    cookie_pair(headers, auth::SESSION_COOKIE)
}

/// The `name=value` pair of the cookie `name` a response sets, as a request's
/// `Cookie` header carries it back.
pub(crate) fn cookie_pair(headers: &HeaderMap, name: &str) -> String {
    set_cookie(headers, name)
        .unwrap_or_else(|| panic!("the {name} cookie is set"))
        .split(';')
        .next()
        .expect("a name=value pair")
        .to_string()
}

/// The whole `Set-Cookie` value a response sets for the cookie `name`,
/// attributes included, if it sets one.
pub(crate) fn set_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with(&format!("{name}=")))
        .map(ToString::to_string)
}

/// How many rows `sessions` holds.
pub(crate) async fn session_count(pool: &SqlitePool) -> i64 {
    let (sessions,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sessions")
        .fetch_one(pool)
        .await
        .expect("count sessions");
    sessions
}

/// The public origin a [`FakeProvider`] app is configured with.
pub(crate) const FAKE_ORIGIN: &str = "http://localhost:3000";

/// The `state` every [`FakeProvider`] sign-in carries.
pub(crate) const FAKE_STATE: &str = "fake-state";

/// The PKCE verifier a [`FakeProvider`] sign-in carries, which its exchange
/// requires back, so a test passes only if the in-flight cookie returned it.
const FAKE_VERIFIER: &str = "fake-verifier";

/// The code a [`FakeProvider`]'s exchange fails on, as a provider that
/// answered with an error would.
pub(crate) const FAILING_CODE: &str = "fails-at-the-provider";

/// An identity provider, `fake` and named "Fake", that reports `emails` for
/// any code but [`FAILING_CODE`].
pub(crate) struct FakeProvider {
    emails: Vec<ReportedEmail>,
    /// Whether login fails, as a provider whose endpoints couldn't be
    /// discovered does.
    unreachable: bool,
}

impl FakeProvider {
    /// A provider reporting each `(address, verified)` of `emails`.
    pub(crate) fn reporting(emails: &[(&str, bool)]) -> Self {
        Self {
            emails: emails
                .iter()
                .map(|&(address, verified)| ReportedEmail {
                    address: address.to_string(),
                    verified,
                })
                .collect(),
            unreachable: false,
        }
    }

    /// A provider that can't be reached, so no sign-in through it starts.
    pub(crate) fn unreachable() -> Self {
        Self {
            unreachable: true,
            ..Self::reporting(&[])
        }
    }
}

impl IdentityProvider for FakeProvider {
    fn slug(&self) -> &'static str {
        "fake"
    }

    fn name(&self) -> &'static str {
        "Fake"
    }

    fn authorize_url<'a>(&'a self, redirect_uri: &'a Url) -> AuthorizeFuture<'a> {
        if self.unreachable {
            return Box::pin(future::ready(Err(ProviderError::new(
                "the provider is unreachable",
            ))));
        }
        let mut url = Url::parse("https://fake.example/authorize").expect("a URL");
        url.query_pairs_mut()
            .append_pair("redirect_uri", redirect_uri.as_str())
            .append_pair("state", FAKE_STATE);
        Box::pin(future::ready(Ok((
            url,
            PendingSignIn::new(FAKE_STATE.to_string(), FAKE_VERIFIER.to_string()),
        ))))
    }

    fn exchange<'a>(
        &'a self,
        code: String,
        pending: PendingSignIn,
        redirect_uri: &'a Url,
    ) -> ExchangeFuture<'a> {
        Box::pin(async move {
            assert_eq!(pending.pkce_verifier(), FAKE_VERIFIER);
            assert_eq!(
                redirect_uri.as_str(),
                format!("{FAKE_ORIGIN}/auth/fake/callback")
            );
            if code == FAILING_CODE {
                Err(ProviderError::new("the provider refused the code"))
            } else {
                Ok(self.emails.clone())
            }
        })
    }
}

/// The server's router over `pool` with `provider` on, at [`FAKE_ORIGIN`],
/// and the dev sign-in `dev_auth` on or off.
pub(crate) fn provider_app(pool: SqlitePool, provider: FakeProvider, dev_auth: bool) -> Router {
    let origin = Url::parse(FAKE_ORIGIN).expect("a URL");
    server::app(
        AppState::new(pool, REGISTRIES, CAMPAIGNS)
            .with_dev_auth(dev_auth)
            .with_identity_providers(&origin, vec![Arc::new(provider)]),
    )
}

/// `GET uri` on `app` with a loopback `Host` and `cookie` if there is one:
/// the response's status, headers and body.
pub(crate) async fn get(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder()
        .uri(uri)
        .header(header::HOST, "localhost");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).expect("build the request"))
        .await
        .expect("a response");
    let status = response.status();
    let headers = response.headers().clone();
    let body = body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    (
        status,
        headers,
        String::from_utf8(body.to_vec()).expect("utf-8 body"),
    )
}

/// The two requests a dev-picker sign-in makes, over whichever transport.
trait DevPicker {
    /// `GET /auth/dev`: the picker page.
    async fn page(&self) -> String;
    /// `POST /auth/dev` picking `id`: the response's status and headers.
    async fn pick(&self, id: &str) -> (StatusCode, HeaderMap);
}

/// The dev picker of a server listening at an address, reached over HTTP.
struct OverHttp(SocketAddr);

impl DevPicker for OverHttp {
    async fn page(&self) -> String {
        http()
            .get(format!("http://{}/auth/dev", self.0))
            .send()
            .await
            .expect("GET the dev picker")
            .text()
            .await
            .expect("the picker page")
    }

    async fn pick(&self, id: &str) -> (StatusCode, HeaderMap) {
        let response = http()
            .post(format!("http://{}/auth/dev", self.0))
            .form(&[("account_id", id)])
            .send()
            .await
            .expect("POST the dev picker");
        (response.status(), response.headers().clone())
    }
}

/// The dev picker of a router served in-process. Its requests name a
/// loopback `Host`, which the picker requires.
struct InProcess<'a>(&'a Router);

impl DevPicker for InProcess<'_> {
    async fn page(&self) -> String {
        let (_, _, page) = get(self.0, "/auth/dev", None).await;
        page
    }

    async fn pick(&self, id: &str) -> (StatusCode, HeaderMap) {
        let request = Request::builder()
            .method("POST")
            .uri("/auth/dev")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("account_id={id}")))
            .expect("build the sign-in request");
        let response = self
            .0
            .clone()
            .oneshot(request)
            .await
            .expect("POST the dev picker");
        (response.status(), response.headers().clone())
    }
}

/// Sign in as the account named `name` through `picker`, the way a browser
/// does; return the session cookie as a `Cookie` header value.
async fn sign_in_through(picker: impl DevPicker, name: &str) -> String {
    let page = picker.page().await;
    let (id, _) = picker_entries(&page)
        .into_iter()
        .find(|(_, label)| label == name)
        .unwrap_or_else(|| panic!("the picker offers {name}: {page}"));
    let (status, headers) = picker.pick(&id).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    session_cookie(&headers)
}

/// Sign in as the account named `name` through the dev picker at `addr`;
/// return the session cookie as a `Cookie` header value.
pub(crate) async fn sign_in_over_http(addr: SocketAddr, name: &str) -> String {
    sign_in_through(OverHttp(addr), name).await
}

/// Serve the router for a `POST /campaigns` test: the dev sign-in on and the
/// [`TEST_ACCOUNT`] signed in. Returns the router and the session cookie.
pub(crate) async fn signed_in_app(pool: SqlitePool, registries: Registries) -> (Router, String) {
    test_account(&pool).await;
    let app = dev_auth_app(pool, registries, true);
    let cookie = sign_in_through(InProcess(&app), TEST_ACCOUNT).await;
    (app, cookie)
}

pub(crate) type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Sign in as the [`TEST_ACCOUNT`] through the dev picker, then open a
/// websocket to a game with that session.
pub(crate) async fn connect(addr: SocketAddr, game_id: &str) -> Client {
    connect_as(addr, game_id, TEST_ACCOUNT).await
}

/// Sign in as the account named `name` through the dev picker, then open a
/// websocket to a game with that session.
pub(crate) async fn connect_as(addr: SocketAddr, game_id: &str, name: &str) -> Client {
    let cookie = sign_in_over_http(addr, name).await;
    connect_with(addr, game_id, Some(&cookie)).await
}

/// Open a websocket to a game, sending `cookie` on the upgrade if there is one.
pub(crate) async fn connect_with(addr: SocketAddr, game_id: &str, cookie: Option<&str>) -> Client {
    let request = ws_request(addr, game_id, cookie);
    let (ws, _response) = connect_async(request).await.expect("ws connect");
    ws
}

/// The upgrade request for a game's websocket, carrying `cookie` if there is
/// one.
fn ws_request(addr: SocketAddr, game_id: &str, cookie: Option<&str>) -> Request<()> {
    let mut request = format!("ws://{addr}/ws/{game_id}")
        .into_client_request()
        .expect("a websocket request");
    if let Some(cookie) = cookie {
        request
            .headers_mut()
            .insert(header::COOKIE, cookie.parse().expect("a cookie header"));
    }
    request
}

/// Sign in as the [`TEST_ACCOUNT`], then open a websocket to a game the way a
/// page served from `origin` would, with `origin` as the upgrade's `Origin`
/// header. The socket if the upgrade went through, or the status it was
/// refused with.
pub(crate) async fn connect_from_origin(
    addr: SocketAddr,
    game_id: &str,
    origin: &str,
) -> Result<Client, StatusCode> {
    let cookie = sign_in_over_http(addr, TEST_ACCOUNT).await;
    let mut request = ws_request(addr, game_id, Some(&cookie));
    request
        .headers_mut()
        .insert(header::ORIGIN, origin.parse().expect("an origin header"));
    match connect_async(request).await {
        Ok((ws, _response)) => Ok(ws),
        Err(Error::Http(response)) => {
            Err(StatusCode::from_u16(response.status().as_u16()).expect("an HTTP status"))
        }
        Err(error) => panic!("ws connect: {error}"),
    }
}

/// Read `ws` to its end and require it to be closed with
/// [`protocol::CLOSE_UNAUTHENTICATED`] before any message arrives.
pub(crate) async fn assert_closed_unauthenticated(ws: &mut Client) {
    assert_closed_with(ws, protocol::CLOSE_UNAUTHENTICATED).await;
}

/// How long a bounded read waits before it fails the test, so a frame that
/// never comes fails the test rather than hanging it.
const READ_BOUND: Duration = Duration::from_secs(5);

/// Read `ws` to its end and require it to be closed with `code` within
/// [`READ_BOUND`], with no message read on the way.
pub(crate) async fn assert_closed_with(ws: &mut Client, code: u16) {
    let closed = async {
        loop {
            match ws
                .next()
                .await
                .expect("a close frame")
                .expect("no ws error")
            {
                Message::Close(Some(frame)) => {
                    assert_eq!(frame.code, CloseCode::from(code), "the close code");
                    return;
                }
                Message::Text(text) => panic!("no message before the close: {text}"),
                Message::Close(None) => panic!("the close carries a code"),
                _ => {}
            }
        }
    };
    time::timeout(READ_BOUND, closed)
        .await
        .unwrap_or_else(|_| panic!("closed with {code} within {READ_BOUND:?}"));
}

/// Read `ws` to its end and require it to end within [`READ_BOUND`], with no
/// message read on the way. Unlike [`assert_closed_with`], any end counts: a
/// close frame with or without a code, the stream ending, or a read error.
pub(crate) async fn assert_ended(ws: &mut Client) {
    let ended = async {
        loop {
            match ws.next().await {
                None | Some(Err(_) | Ok(Message::Close(_))) => return,
                Some(Ok(Message::Text(text))) => panic!("no message before the end: {text}"),
                Some(Ok(_)) => {}
            }
        }
    };
    time::timeout(READ_BOUND, ended)
        .await
        .unwrap_or_else(|_| panic!("the socket ended within {READ_BOUND:?}"));
}

/// Send a client message as JSON text.
pub(crate) async fn send(ws: &mut Client, msg: &ClientMessage) {
    let json = serde_json::to_string(msg).expect("serialize ClientMessage");
    ws.send(Message::Text(json.into())).await.expect("ws send");
}

/// Receive the next [`ServerMessage`], skipping ping/pong frames.
pub(crate) async fn recv(ws: &mut Client) -> ServerMessage {
    loop {
        match ws.next().await.expect("stream open").expect("no ws error") {
            Message::Text(text) => {
                return serde_json::from_str(text.as_str()).expect("valid ServerMessage");
            }
            Message::Close(_) => panic!("server closed the connection unexpectedly"),
            _ => {}
        }
    }
}

/// [`recv`], failing the test if no message arrives within [`READ_BOUND`].
pub(crate) async fn recv_within(ws: &mut Client) -> ServerMessage {
    time::timeout(READ_BOUND, recv(ws))
        .await
        .unwrap_or_else(|_| panic!("a message within {READ_BOUND:?}"))
}

/// Set the stored format version of `game_id`: how a test stores a game this
/// build can't resume.
pub(crate) async fn set_format_version(pool: &SqlitePool, game_id: &str, version: i64) {
    let edited = sqlx::query("UPDATE games SET format_version = ? WHERE game_id = ?")
        .bind(version)
        .bind(game_id)
        .execute(pool)
        .await
        .expect("edit the stored format version");
    assert_eq!(
        edited.rows_affected(),
        1,
        "one game's format version is edited"
    );
}

/// Set one JSON field, at `path`, of the answer logged at `seq` for `game_id`:
/// the stored-row edit that simulates an engine change between `apply` and
/// `load`.
pub(crate) async fn set_logged(
    pool: &SqlitePool,
    game_id: &str,
    seq: i64,
    path: &str,
    value: impl Serialize,
) {
    let value = serde_json::to_string(&value).expect("serialize the edited value");
    let edited = sqlx::query(
        "UPDATE actions SET answer = json_set(answer, ?, json(?)) WHERE game_id = ? AND seq = ?",
    )
    .bind(path)
    .bind(value)
    .bind(game_id)
    .bind(seq)
    .execute(pool)
    .await
    .expect("edit the logged answer");
    assert_eq!(edited.rows_affected(), 1, "one logged answer is edited");
}

/// How many `games` and `actions` rows `game_id` has.
pub(crate) async fn stored_rows(pool: &SqlitePool, game_id: &str) -> (i64, i64) {
    let (games,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM games WHERE game_id = ?")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .expect("count games");
    let (actions,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM actions WHERE game_id = ?")
        .bind(game_id)
        .fetch_one(pool)
        .await
        .expect("count actions");
    (games, actions)
}
