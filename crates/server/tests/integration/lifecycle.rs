//! Campaign lifecycle HTTP: `POST /campaigns` creates a campaign in its lobby
//! and returns its id; the campaign is stored, with its creator as its first
//! member, so a later WS connect to the id finds it.

use axum::body;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use protocol::CampaignId;
use serde_json::Value;
use tower::ServiceExt as _;

use crate::common::{self, TEST_CAMPAIGN};

/// Post `body` to `POST /campaigns` as the signed-in [`common::TEST_ACCOUNT`],
/// over a fresh database; return the response's status and JSON body, and
/// the database.
async fn post_campaigns(body: &str) -> (StatusCode, Value, sqlx::SqlitePool) {
    let pool = common::memory_pool().await;
    let (app, cookie) = common::signed_in_app(pool.clone(), common::REGISTRIES).await;
    let request = Request::builder()
        .method("POST")
        .uri("/campaigns")
        .header("content-type", "application/json")
        .header("cookie", &cookie)
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json, pool)
}

#[tokio::test]
async fn post_campaigns_creates_a_campaign_and_returns_its_id() {
    let (status, json, pool) =
        post_campaigns(&format!(r#"{{"campaign":"{}"}}"#, TEST_CAMPAIGN.id)).await;
    assert_eq!(status, StatusCode::CREATED);
    let campaign_id = json["campaign_id"]
        .as_str()
        .expect("campaign_id is a string");

    // The campaign is stored, and its creator is its first member.
    let creator = common::test_account(&pool).await;
    let members = server::campaign::members_of(&pool, &CampaignId::new(campaign_id))
        .await
        .expect("read the members");
    assert_eq!(members, [creator]);
}

#[tokio::test]
async fn post_campaigns_naming_an_unknown_campaign_is_bad_request() {
    let (status, _, _) = post_campaigns(r#"{"campaign":"no-such-campaign"}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
