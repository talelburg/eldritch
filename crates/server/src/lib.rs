//! Eldritch server library: HTTP/WS surface + `SQLite` persistence.
//!
//! The binary (`main.rs`) is a thin wrapper that wires configuration,
//! opens the database, and serves the router built here. Keeping the
//! logic in a library target lets integration tests in `tests/` drive
//! it directly.

pub mod accounts;
pub mod arkham_build;
pub mod auth;
pub mod campaign;
pub mod config;
pub mod db;
mod dev_campaign;
pub mod fingerprint;
mod id;
pub mod lifecycle;
mod room;
mod rooms;
mod scenario_result;
pub mod session;
pub mod shutdown;
mod store;
mod stored_campaigns;
mod ws;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{FromRef, State};
use axum::http::StatusCode;
use axum::{routing, Router};
use axum_extra::extract::cookie::Key;
use game_core::engine::Registries;
use scenarios::campaign::Campaign;
use sqlx::SqlitePool;
use tower_http::services::{ServeDir, ServeFile};
use url::{Origin, Url};

use crate::arkham_build::ArkhamBuild;
use crate::auth::oauth::ConfiguredProvider;
use crate::auth::provider::IdentityProvider;
use crate::shutdown::Shutdown;
use crate::stored_campaigns::Rooms;

/// Shared application state handed to every Axum handler.
#[derive(Clone)]
pub struct AppState {
    /// Connection pool for the `SQLite` action-log database.
    pub db: SqlitePool,
    /// The campaigns a campaign can be created of, and loaded as.
    campaigns: Campaigns,
    /// The card and scenario registries the games run against: whether a
    /// campaign's next scenario is built, and whether anybody can still play
    /// it, as its "Your campaigns" entry reads its page.
    registries: Registries,
    /// The campaigns' rooms, each with its broadcast group, loaded once per
    /// campaign from its stored lobby or game, whose games are created, played
    /// and replayed against the card and scenario registries.
    rooms: Rooms,
    /// Directory holding the built client bundle (`index.html`, JS, wasm),
    /// served as the router fallback.
    dist_dir: PathBuf,
    /// Whether the dev pages, the sign-in picker and the dev campaign, are
    /// routed (`--dev-auth`).
    dev_auth: bool,
    /// The identity providers offered at sign-in, in the order the sign-in
    /// screen lists them.
    identity_providers: Vec<ConfiguredProvider>,
    /// The key that encrypts the in-flight sign-in cookie. Random per
    /// process, so a restart drops only the sign-ins in flight.
    cookie_key: Key,
    /// How long a game's socket may go without an inbound frame before it is
    /// closed as gone away.
    silence_timeout: Duration,
    /// The trigger that closes every open game socket with
    /// [`protocol::CLOSE_SERVER_RESTARTING`], and the count of those sockets.
    shutdown: Shutdown,
    /// The origin the hosted client is served from. A game socket opened by
    /// a page from any other origin is refused; with none, no origin is
    /// checked.
    public_origin: Option<Origin>,
    /// Where a deck given as a link is fetched from.
    arkham_build: ArkhamBuild,
}

impl FromRef<AppState> for Key {
    fn from_ref(state: &AppState) -> Self {
        state.cookie_key.clone()
    }
}

impl AppState {
    /// Build application state over a database pool, the registries its
    /// games run against and the campaigns they are played in, serving the
    /// client bundle from the default dev location (`crates/web/dist`,
    /// relative to the workspace root).
    #[must_use]
    pub fn new(db: SqlitePool, registries: Registries, campaigns: Campaigns) -> Self {
        Self::new_with_dist(
            db,
            registries,
            campaigns,
            PathBuf::from(config::DEV_DIST_DIR),
        )
    }

    /// Build application state with an explicit client-bundle directory.
    #[must_use]
    pub fn new_with_dist(
        db: SqlitePool,
        registries: Registries,
        campaigns: Campaigns,
        dist_dir: PathBuf,
    ) -> Self {
        Self {
            rooms: stored_campaigns::rooms(db.clone(), registries, campaigns),
            db,
            campaigns,
            registries,
            dist_dir,
            dev_auth: false,
            identity_providers: Vec::new(),
            cookie_key: Key::generate(),
            silence_timeout: protocol::SERVER_SILENCE_TIMEOUT,
            shutdown: Shutdown::new(),
            public_origin: None,
            arkham_build: ArkhamBuild::default(),
        }
    }

    /// Close every open game socket when `shutdown` is triggered. A trigger
    /// nobody holds by default; `main` passes the one its signals fire, and
    /// tests the one they fire themselves.
    #[must_use]
    pub fn with_shutdown(self, shutdown: Shutdown) -> Self {
        Self { shutdown, ..self }
    }

    /// Close a game's socket once it has sent nothing for `silence_timeout`.
    /// [`protocol::SERVER_SILENCE_TIMEOUT`] by default; tests shorten it.
    #[must_use]
    pub fn with_silence_timeout(self, silence_timeout: Duration) -> Self {
        Self {
            silence_timeout,
            ..self
        }
    }

    /// Refuse a game socket opened by a page from any origin but
    /// `public_origin`. None by default, which checks no origin.
    #[must_use]
    pub fn with_public_origin(self, public_origin: &Url) -> Self {
        Self {
            public_origin: Some(public_origin.origin()),
            ..self
        }
    }

    /// Fetch the decks given as links through `arkham_build`.
    /// arkham.build's own API by default; tests point it at a fake.
    #[must_use]
    pub fn with_arkham_build(self, arkham_build: ArkhamBuild) -> Self {
        Self {
            arkham_build,
            ..self
        }
    }

    /// Route the dev pages, the sign-in picker at `/auth/dev` and the dev
    /// campaign at `/auth/dev/campaign`, or not. Off by default. On, they
    /// answer only requests whose `Host` is loopback.
    #[must_use]
    pub fn with_dev_auth(self, dev_auth: bool) -> Self {
        Self { dev_auth, ..self }
    }

    /// Offer sign-in through each of `providers`, in order, each calling back
    /// to `{public_origin}/auth/{slug}/callback`. None by default.
    #[must_use]
    pub fn with_identity_providers(
        self,
        public_origin: &Url,
        providers: Vec<Arc<dyn IdentityProvider>>,
    ) -> Self {
        let identity_providers = providers
            .into_iter()
            .map(|provider| ConfiguredProvider::new(public_origin, provider))
            .collect();
        Self {
            identity_providers,
            ..self
        }
    }
}

/// The registries the production server creates and plays games against.
///
/// They are the real `scenarios::REGISTRY` (which includes The Gathering) and
/// the real `cards::REGISTRY` (the corpus + hand-written abilities). `main`
/// hands them to [`AppState::new_with_dist`]. Tests pass their own pairing
/// instead and build any mock scenario module locally
/// (`crates/server/tests/integration/common/mod.rs`); there is no shared fixture
/// crate-side (ADR 0016).
pub const REGISTRIES: Registries = Registries {
    cards: &cards::REGISTRY,
    scenarios: &scenarios::REGISTRY,
};

/// The campaigns a server creates and loads, which the host passes in beside
/// the registries, as [`AppState::new`] takes them. A stored campaign names
/// one by its [`Campaign::id`].
#[derive(Debug, Clone, Copy)]
pub struct Campaigns(pub &'static [Campaign]);

impl Campaigns {
    /// The campaign whose id is `id`, if it is one of these.
    #[must_use]
    pub fn find(self, id: &str) -> Option<Campaign> {
        self.0.iter().find(|campaign| campaign.id == id).copied()
    }
}

/// The campaigns the production server creates and loads: every one `scenarios`
/// has. `main` hands them to [`AppState::new_with_dist`]; tests pass a list of
/// their own, with a campaign of a mock scenario.
pub const CAMPAIGNS: Campaigns = Campaigns(scenarios::CAMPAIGNS);

/// Build the application router with all routes and shared state.
///
/// The JSON API, `/auth` and the WebSocket take precedence; everything else
/// falls back to the client bundle, with `index.html` as the SPA fallback.
pub fn app(state: AppState) -> Router {
    let index_html = state.dist_dir.join("index.html");
    // `.fallback()` (not `.not_found_service()`) keeps the response at
    // 200 OK — correct for SPA routing, where the browser loads
    // index.html and its JS resolves the path. `not_found_service`
    // would force a 404, which an SPA shouldn't return for its routes.
    let static_files = ServeDir::new(&state.dist_dir).fallback(ServeFile::new(index_html));

    Router::new()
        .route("/health", routing::get(health))
        .route(
            "/campaigns",
            routing::post(lifecycle::create_campaign).get(lifecycle::list_campaigns),
        )
        // A campaign's link is this path too: every method but DELETE falls
        // back to the client, as an unrouted path does. Without it a `GET` of
        // the link would be answered 405.
        .route(
            "/campaigns/{campaign_id}",
            routing::delete(lifecycle::delete_campaign).fallback_service(static_files.clone()),
        )
        .nest("/auth", auth::router(&state))
        .route("/ws/{campaign_id}", routing::get(ws::campaign_ws))
        .fallback_service(static_files)
        .with_state(state)
}

/// Readiness probe: `200 OK` if the database answers a trivial query,
/// `503 Service Unavailable` otherwise.
async fn health(State(state): State<AppState>) -> StatusCode {
    match sqlx::query("SELECT 1").execute(&state.db).await {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}
