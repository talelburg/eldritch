//! The production server runs on the real `scenarios` + `cards` registries.
//!
//! `POST /campaigns` for Night of the Zealot succeeds and real card codes
//! resolve. This module hands the server the *production* pairing,
//! `server::REGISTRIES`, where the other test modules pass the mock pairing
//! from `common`. It also sets a game up from every pick a lobby can seat:
//! each default deck, with its fixed weakness and with a random one.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cards::decks::{self, WeaknessChoice};
use cards::impls::dr_milan_christopher;
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorRecord;
use protocol::campaign_page::Start;
use protocol::GameId;
use scenarios::night_of_the_zealot;
use scenarios::the_gathering::ID as GATHERING_SCENARIO_ID;
use server::session::GameSession;
use tower::ServiceExt as _;

use crate::common;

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

/// Every investigator Start can seat seats a game of The Gathering: each of
/// the five default decks, in both weakness modes, each with the basic
/// weakness Begin campaign deals it, ten games in all.
#[tokio::test]
async fn every_default_deck_seats_in_both_weakness_modes() {
    let pool = common::memory_pool().await;
    let creator = common::test_account(&pool).await;

    for (n, deck) in decks::DEFAULT_DECKS.iter().enumerate() {
        for choice in [WeaknessChoice::Fixed, WeaknessChoice::Random] {
            let basic_weaknesses = decks::deal_basic_weaknesses(
                decks::weakness_pool(),
                &[deck.basic_weakness(choice)],
                |_| 0,
            )
            .expect("the pool holds a weakness");
            let roster = vec![deck.seated(&InvestigatorRecord {
                basic_weaknesses,
                ..InvestigatorRecord::default()
            })];
            let created = GameSession::set_up(
                server::REGISTRIES,
                GameId::new(format!("g-{n}-{choice:?}")),
                Start {
                    scenario_id: ScenarioId::new(GATHERING_SCENARIO_ID),
                    roster: roster.clone(),
                    lead: 0,
                    assignment: common::assign_all(creator, &roster),
                },
                common::new_record(),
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
