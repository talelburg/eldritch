//! The production server runs on the real `scenarios` + `cards` registries.
//!
//! `POST /campaigns` for Night of the Zealot succeeds and real card codes
//! resolve. This module hands the server the *production* pairing,
//! `server::REGISTRIES`, where the other test modules pass the mock pairing
//! from `common`. It also sets a game up from each of arkham.build's five
//! Core starter decks, imported as a lobby imports them.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cards::impls::dr_milan_christopher;
use cards::weakness_pool;
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorRecord;
use protocol::campaign_page::Start;
use protocol::GameId;
use scenarios::night_of_the_zealot;
use scenarios::the_gathering::ID as GATHERING_SCENARIO_ID;
use server::session::GameSession;
use tower::ServiceExt as _;

use crate::common;
use crate::common::arkham_build::{starter_decklist, STARTERS};

#[test]
fn the_production_registries_resolve_the_gathering_and_real_cards() {
    let scenario = server::REGISTRIES.scenarios;
    let id = ScenarioId::new(GATHERING_SCENARIO_ID);
    assert!(
        (scenario.module_for)(&id).is_some(),
        "The Gathering scenario module must resolve"
    );

    let cards = server::REGISTRIES.cards;
    // A real card with both corpus metadata and a hand-written `abilities()`
    // impl.
    let code = dr_milan_christopher::CODE;
    assert!(
        cards.metadata_for(&code).is_some(),
        "real card metadata must resolve from cards::REGISTRY"
    );
    assert!(
        cards.abilities_for(&code).is_some(),
        "real card abilities must resolve from cards::REGISTRY"
    );
}

#[tokio::test]
async fn post_campaigns_creates_night_of_the_zealot_against_the_production_registries() {
    let pool = common::memory_pool().await;
    let (app, cookie) = common::signed_in_app(pool, server::REGISTRIES).await;

    let request = Request::builder()
        .method("POST")
        .uri("/campaigns")
        .header("content-type", "application/json")
        .header("cookie", &cookie)
        .body(Body::from(format!(
            r#"{{"campaign":"{}"}}"#,
            night_of_the_zealot::CAMPAIGN.id
        )))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
}

/// Each of arkham.build's five Core starter decks, imported, seats a game of
/// The Gathering with a basic weakness Begin campaign deals it.
#[tokio::test]
async fn every_starter_deck_seats() {
    let pool = common::memory_pool().await;
    let creator = common::test_account(&pool).await;

    for (n, id) in STARTERS.iter().enumerate() {
        let basic_weaknesses =
            weakness_pool::deal_basic_weaknesses(weakness_pool::weakness_pool(), 1, |_| n)
                .expect("the pool holds a weakness");
        let roster = vec![starter_decklist(id).seated(&InvestigatorRecord {
            basic_weaknesses,
            ..InvestigatorRecord::default()
        })];
        let created = GameSession::set_up(
            server::REGISTRIES,
            GameId::new(format!("g-{id}")),
            Start {
                scenario_id: ScenarioId::new(GATHERING_SCENARIO_ID),
                roster: roster.clone(),
                lead: 0,
                assignment: common::assign_all(creator, &roster),
            },
            common::new_record(),
        );

        assert!(created.is_ok(), "starter {id}: {:?}", created.err());
    }
}
