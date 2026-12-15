//! The production server runs on the real `scenarios` + `cards` registries.
//!
//! `POST /games` for The Gathering succeeds and real card codes
//! resolve. This module hands the server the *production* pairing,
//! `server::REGISTRIES`, where the other test modules pass the mock pairing
//! from `common`. It also sets a game up from every pick a lobby can seat:
//! each default deck, with its fixed weakness and with a random one.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cards::decks::{self, WeaknessChoice};
use cards::impls::dr_milan_christopher;
use game_core::scenario::ScenarioId;
use game_core::state::CardCode;
use protocol::lobby::Start;
use protocol::GameId;
use scenarios::the_gathering::ID as GATHERING_SCENARIO_ID;
use server::session::GameSession;
use tower::ServiceExt as _;

use crate::common;

/// A real card with both corpus metadata and a hand-written `abilities()`
/// impl — Dr. Milan Christopher 01033.
const REAL_CARD: &str = dr_milan_christopher::CODE;

#[test]
fn the_production_registries_resolve_the_gathering_and_real_cards() {
    let scenario = server::REGISTRIES.scenarios;
    let id = ScenarioId::new(GATHERING_SCENARIO_ID);
    assert!(
        (scenario.module_for)(&id).is_some(),
        "The Gathering scenario module must resolve"
    );

    let cards = server::REGISTRIES.cards;
    let code = CardCode(REAL_CARD.into());
    assert!(
        (cards.metadata_for)(&code).is_some(),
        "real card metadata must resolve from cards::REGISTRY"
    );
    assert!(
        (cards.abilities_for)(&code).is_some(),
        "real card abilities must resolve from cards::REGISTRY"
    );
}

#[tokio::test]
async fn post_games_creates_the_gathering_against_the_production_registries() {
    let pool = common::memory_pool().await;
    let (app, cookie) = common::signed_in_app(pool, server::REGISTRIES).await;

    let request = Request::builder()
        .method("POST")
        .uri("/games")
        .header("content-type", "application/json")
        .header("cookie", &cookie)
        .body(Body::from(format!(
            r#"{{"scenario_id":"{GATHERING_SCENARIO_ID}"}}"#
        )))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
}

/// Every pick a lobby's Start can seat seats a game of The Gathering: each of
/// the five default decks, in both weakness modes, ten games in all.
#[tokio::test]
async fn every_default_deck_seats_in_both_weakness_modes() {
    let pool = common::memory_pool().await;
    let creator = common::test_account(&pool).await;

    for (n, deck) in decks::DEFAULT_DECKS.iter().enumerate() {
        for choice in [WeaknessChoice::Fixed, WeaknessChoice::Random] {
            let roster = vec![deck.roster_entry(choice)];
            let created = GameSession::set_up(
                server::REGISTRIES,
                GameId::new(format!("g-{n}-{choice:?}")),
                creator,
                Start {
                    scenario_id: ScenarioId::new(GATHERING_SCENARIO_ID),
                    roster: roster.clone(),
                    lead: 0,
                    assignment: common::assign_all(creator, &roster),
                },
            );

            assert!(
                created.is_ok(),
                "{} {choice:?}: {:?}",
                deck.investigator,
                created.err()
            );
        }
    }
}
