//! A loopback fake of arkham.build's public API, which a test server fetches
//! decks from in place of the real one: the GitHub adapter test's pattern.
//!
//! It serves arkham.build's five Core starter decks, saved from
//! `https://api.arkham.build/v1/public/share/<id>` on 2026-12-21 with the
//! author's `user_id` zeroed, and any variant a test adds. A variant is a
//! starter edited in the test, never a deck saved from a player.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use axum::{routing, Json, Router};
use card_dsl::card_data::CardCode;
use cards::decklist::{self, Decklist};
use cards::impls::{agnes_baker, daisy_walker, roland_banks, skids_otoole, wendy_adams};
use protocol::deck_json::DeckJson;
use serde::Deserialize;
use serde_json::Value;
use tokio::net::TcpListener;
use url::Url;

/// Roland Banks's starter deck, `2624931`.
pub(crate) const ROLAND_STARTER: &str = "2624931";
/// Daisy Walker's starter deck, `2624938`.
pub(crate) const DAISY_STARTER: &str = "2624938";
/// "Skids" O'Toole's starter deck, `2624940`.
pub(crate) const SKIDS_STARTER: &str = "2624940";
/// Agnes Baker's starter deck, `2624944`.
pub(crate) const AGNES_STARTER: &str = "2624944";
/// Wendy Adams's starter deck, `2624949`.
pub(crate) const WENDY_STARTER: &str = "2624949";

/// The five starter decks' ids, in investigator order.
pub(crate) const STARTERS: [&str; 5] = [
    ROLAND_STARTER,
    DAISY_STARTER,
    SKIDS_STARTER,
    AGNES_STARTER,
    WENDY_STARTER,
];

/// The id of `investigator`'s starter deck on arkham.build, which the fake
/// serves.
///
/// # Panics
///
/// If `investigator` isn't one of the five Core investigators.
pub(crate) fn starter_of(investigator: &CardCode) -> &'static str {
    [
        (roland_banks::CODE, ROLAND_STARTER),
        (daisy_walker::CODE, DAISY_STARTER),
        (skids_otoole::CODE, SKIDS_STARTER),
        (agnes_baker::CODE, AGNES_STARTER),
        (wendy_adams::CODE, WENDY_STARTER),
    ]
    .into_iter()
    .find_map(|(code, starter)| (code == *investigator).then_some(starter))
    .unwrap_or_else(|| panic!("{investigator} has no starter deck"))
}

/// The starter deck `id`, as arkham.build serves it.
///
/// # Panics
///
/// If `id` isn't one of the [`STARTERS`].
pub(crate) fn starter(id: &str) -> Value {
    let json = match id {
        ROLAND_STARTER => include_str!("../../fixtures/arkham_build/2624931.json"),
        DAISY_STARTER => include_str!("../../fixtures/arkham_build/2624938.json"),
        SKIDS_STARTER => include_str!("../../fixtures/arkham_build/2624940.json"),
        AGNES_STARTER => include_str!("../../fixtures/arkham_build/2624944.json"),
        WENDY_STARTER => include_str!("../../fixtures/arkham_build/2624949.json"),
        other => panic!("{other} is not a saved starter deck"),
    };
    serde_json::from_str(json).expect("a saved starter deck parses")
}

/// The starter deck `id` as an import of it into the production registry
/// keeps it: the decklist Start seats, for a test that seats one without a
/// lobby.
///
/// # Panics
///
/// If `id` isn't one of the [`STARTERS`].
pub(crate) fn starter_decklist(id: &str) -> Decklist {
    let json: DeckJson = serde_json::from_value(starter(id)).expect("a starter is a deck");
    decklist::import(&json.deck(), &cards::REGISTRY).expect("every starter imports")
}

/// Which of the API's two paths, and which kind of `share`, answers a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Endpoint {
    /// `share/<id>`: an `ArkhamDB` deck, by its number.
    Deck,
    /// `share/<id>?type=decklist`: a published `ArkhamDB` decklist.
    Decklist,
    /// `share_history/<id>`: an arkham.build deck's versions, newest first.
    History,
}

/// What the fake answers one request with.
#[derive(Debug, Clone)]
pub(crate) enum Answer {
    /// `200` with this JSON body.
    Json(Value),
    /// This status, with arkham.build's 404 body.
    Status(u16),
    /// `200` with this body, which isn't JSON.
    Text(&'static str),
}

/// The fake, served on a loopback port. Cloning it shares its answers.
#[derive(Debug, Clone)]
pub(crate) struct FakeArkhamBuild {
    base: Url,
    fake: Fake,
}

/// What the fake's routes share: the answers, and how many requests it has
/// had.
#[derive(Debug, Clone, Default)]
struct Fake {
    answers: Arc<Mutex<HashMap<(Endpoint, String), Answer>>>,
    requests: Arc<AtomicUsize>,
}

impl FakeArkhamBuild {
    /// Serve the fake, answering `share/<id>` of each starter deck with it,
    /// and everything else with a 404.
    pub(crate) async fn serve() -> Self {
        let answers: HashMap<(Endpoint, String), Answer> = STARTERS
            .iter()
            .map(|id| {
                (
                    (Endpoint::Deck, (*id).to_string()),
                    Answer::Json(starter(id)),
                )
            })
            .collect();
        let fake = Fake {
            answers: Arc::new(Mutex::new(answers)),
            requests: Arc::default(),
        };
        let app = Router::new()
            .route("/v1/public/share/{id}", routing::get(share))
            .route("/v1/public/share_history/{id}", routing::get(share_history))
            .with_state(fake.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = Url::parse(&format!("http://{}", listener.local_addr().expect("addr")))
            .expect("a loopback URL");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
        Self { base, fake }
    }

    /// The base URL the server is pointed at.
    pub(crate) fn base(&self) -> &Url {
        &self.base
    }

    /// Answer `endpoint`'s request for `id` with `answer` from now on.
    pub(crate) fn answer(&self, endpoint: Endpoint, id: &str, answer: Answer) {
        self.fake
            .answers
            .lock()
            .expect("the answers' lock")
            .insert((endpoint, id.to_string()), answer);
    }

    /// How many requests the fake has had, answered or not.
    pub(crate) fn requests(&self) -> usize {
        self.fake.requests.load(Ordering::SeqCst)
    }

    /// Serve `versions`, newest first, as the arkham.build deck `id`'s
    /// history.
    pub(crate) fn history(&self, id: &str, versions: Vec<Value>) {
        self.answer(Endpoint::History, id, Answer::Json(Value::Array(versions)));
    }
}

/// `share`'s query: `type=decklist` for a published decklist.
#[derive(Deserialize)]
struct ShareQuery {
    #[serde(rename = "type")]
    kind: Option<String>,
}

async fn share(
    State(fake): State<Fake>,
    Path(id): Path<String>,
    Query(query): Query<ShareQuery>,
) -> Response {
    let endpoint = match query.kind.as_deref() {
        Some("decklist") => Endpoint::Decklist,
        _ => Endpoint::Deck,
    };
    respond(&fake, endpoint, id)
}

async fn share_history(State(fake): State<Fake>, Path(id): Path<String>) -> Response {
    respond(&fake, Endpoint::History, id)
}

/// Count the request, and answer it with the answer registered for
/// `endpoint` and `id`, or arkham.build's 404.
fn respond(fake: &Fake, endpoint: Endpoint, id: String) -> Response {
    fake.requests.fetch_add(1, Ordering::SeqCst);
    let answer = fake
        .answers
        .lock()
        .expect("the answers' lock")
        .get(&(endpoint, id))
        .cloned()
        .unwrap_or(Answer::Status(404));
    match answer {
        Answer::Json(body) => Json(body).into_response(),
        Answer::Text(body) => body.into_response(),
        Answer::Status(status) => (
            StatusCode::from_u16(status).expect("a status"),
            Json(serde_json::json!({ "message": "No share was found for this deck" })),
        )
            .into_response(),
    }
}
