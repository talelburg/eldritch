//! The server serves the client bundle from its dist dir as a router
//! fallback, with `index.html` as the SPA fallback. Uses a
//! committed fixture dir because the real `crates/web/dist/` is
//! gitignored (Trunk output) and absent in CI/fresh checkouts.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::{body, Router};
use server::db::MIGRATOR;
use server::AppState;
use sqlx::sqlite::SqlitePoolOptions;
use tower::ServiceExt as _;

use crate::common::FIXTURE_DIST;

async fn app_with_fixture_dist() -> Router {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory sqlite");
    MIGRATOR.run(&pool).await.expect("migrate");
    server::app(AppState::new_with_dist(
        pool,
        server::REGISTRIES,
        server::CAMPAIGNS,
        FIXTURE_DIST.into(),
    ))
}

async fn body_string(response: Response) -> String {
    let bytes = body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn root_serves_index_html() {
    let app = app_with_fixture_dist().await;
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_string(response).await.contains("eldritch-test-bundle"),
        "GET / serves the bundle's index.html"
    );
}

#[tokio::test]
async fn unknown_route_falls_back_to_index_html() {
    let app = app_with_fixture_dist().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/game/abc/some-spa-route")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_string(response).await.contains("eldritch-test-bundle"),
        "an unmatched route falls back to index.html (SPA routing)"
    );
}

/// A campaign's link is `/campaigns/{id}`: `DELETE /campaigns/{id}` is
/// routed, and a `GET` of a campaign's address falls through to the client,
/// which reads the id.
#[tokio::test]
async fn a_campaigns_link_serves_index_html() {
    let app = app_with_fixture_dist().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/campaigns/0b6f3f9e-2d1c-4c55-9d7e-3f6a1f2b8c4d")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_string(response).await.contains("eldritch-test-bundle"));
}

/// An old game's address, `/games/{id}`, is routed nowhere: a `GET` of it
/// falls through to the client, which opens the home page.
#[tokio::test]
async fn an_old_games_address_serves_index_html() {
    let app = app_with_fixture_dist().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/games/0b6f3f9e-2d1c-4c55-9d7e-3f6a1f2b8c4d")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_string(response).await.contains("eldritch-test-bundle"));
}
