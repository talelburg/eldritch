//! Signing in: the session cookie, `/auth/me`, sign-out, the dev picker and
//! its guards, and the sign-in `POST /campaigns` and a campaign's WebSocket
//! require.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use protocol::{SignInMethod, SignInRequired, SignedIn};
use reqwest::Response;
use server::{auth, AppState};
use sqlx::SqlitePool;
use tokio::time;
use tower::ServiceExt as _;

use crate::common::{self, TEST_ACCOUNT, TEST_CAMPAIGN};

/// The sign-in methods a `401` from `/auth/me` lists.
async fn methods(response: Response) -> Vec<SignInMethod> {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body: SignInRequired =
        serde_json::from_slice(&response.bytes().await.expect("a body")).expect("a method list");
    body.methods
}

/// The status `app`, serving the fixture bundle, answers `method path` with
/// `host` as the `Host`. The bundle is there so a path that fell through to
/// the client bundle would answer `200`, which a missing bundle would hide.
async fn status(dev_auth: bool, method: &str, path: &str, host: &str) -> StatusCode {
    let app = server::app(
        AppState::new_with_dist(
            common::memory_pool().await,
            common::REGISTRIES,
            common::CAMPAIGNS,
            common::FIXTURE_DIST.into(),
        )
        .with_dev_auth(dev_auth),
    );
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, host)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("account_id=1"))
        .expect("build the request");
    app.oneshot(request).await.expect("a response").status()
}

#[tokio::test]
async fn without_the_flag_the_dev_routes_are_not_found() {
    for method in ["GET", "POST"] {
        assert_eq!(
            status(false, method, "/auth/dev", "localhost").await,
            StatusCode::NOT_FOUND,
            "{method} /auth/dev"
        );
    }
}

#[tokio::test]
async fn with_the_flag_the_dev_routes_are_not_found_for_a_public_host() {
    for method in ["GET", "POST"] {
        for host in ["eldritch.gripe", "eldritch.gripe:443"] {
            assert_eq!(
                status(true, method, "/auth/dev", host).await,
                StatusCode::NOT_FOUND,
                "{method} /auth/dev for {host}"
            );
        }
    }
}

/// The `Host` is checked before the body is read, so a public request is
/// `404` whatever it carries, not the `415` or `422` of an unreadable form.
#[tokio::test]
async fn with_the_flag_a_dev_sign_in_for_a_public_host_is_not_found_whatever_its_body() {
    for (content_type, body) in [
        ("application/x-www-form-urlencoded", "account_id=not-an-id"),
        ("application/x-www-form-urlencoded", ""),
        ("text/plain", "account_id=1"),
    ] {
        let app = common::dev_auth_app(common::memory_pool().await, common::REGISTRIES, true);
        let request = Request::builder()
            .method("POST")
            .uri("/auth/dev")
            .header(header::HOST, "eldritch.gripe")
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body))
            .expect("build the request");

        assert_eq!(
            app.oneshot(request).await.expect("a response").status(),
            StatusCode::NOT_FOUND,
            "{content_type}: {body:?}"
        );
    }
}

#[tokio::test]
async fn with_the_flag_the_dev_picker_answers_every_loopback_host() {
    for host in [
        "localhost",
        "localhost:8000",
        "127.0.0.1:3000",
        "[::1]:8000",
    ] {
        assert_eq!(
            status(true, "GET", "/auth/dev", host).await,
            StatusCode::OK,
            "{host}"
        );
    }
}

#[tokio::test]
async fn an_unrouted_auth_path_is_not_found() {
    assert_eq!(
        status(true, "GET", "/auth/nowhere", "localhost").await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn signed_out_me_lists_the_dev_picker_when_it_is_on() {
    let addr = common::serve_dev_auth(common::memory_pool().await, true).await;

    assert_eq!(
        methods(common::me(addr, None).await).await,
        vec![SignInMethod {
            label: "Dev sign-in".to_string(),
            url: "/auth/dev".to_string(),
        }]
    );
}

#[tokio::test]
async fn signed_out_me_lists_no_method_without_the_dev_picker() {
    let addr = common::serve_dev_auth(common::memory_pool().await, false).await;

    assert_eq!(methods(common::me(addr, None).await).await, vec![]);
}

#[tokio::test]
async fn picking_an_account_on_the_dev_picker_signs_in_as_it() {
    let pool = common::memory_pool().await;
    common::test_account(&pool).await;
    let addr = common::serve_dev_auth(pool, true).await;

    let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;

    let response = common::me(addr, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let signed_in: SignedIn =
        serde_json::from_slice(&response.bytes().await.expect("a body")).expect("an account");
    assert_eq!(signed_in.display_name, TEST_ACCOUNT);
}

/// Signed out, creating a campaign is refused whatever the body: one that
/// would create a campaign, and one the server couldn't read at all.
#[tokio::test]
async fn creating_a_campaign_signed_out_is_unauthorized() {
    let addr = common::serve_dev_auth(common::memory_pool().await, true).await;

    for body in [
        format!(r#"{{"campaign":"{}"}}"#, TEST_CAMPAIGN.id),
        "{}".to_string(),
    ] {
        let response = common::http()
            .post(format!("http://{addr}/campaigns"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.clone())
            .send()
            .await
            .expect("POST /campaigns");

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{body}");
    }
}

#[tokio::test]
async fn a_socket_without_a_session_is_closed_as_unauthenticated() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-signed-out").await.campaign_id;
    let addr = common::serve_dev_auth(pool, true).await;

    let mut ws = common::connect_with(addr, campaign.as_str(), None).await;

    common::assert_closed_unauthenticated(&mut ws).await;
}

#[tokio::test]
async fn a_socket_with_an_unknown_session_is_closed_as_unauthenticated() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-unknown").await.campaign_id;
    let addr = common::serve_dev_auth(pool, true).await;

    let cookie = format!("{}=not-a-session", auth::SESSION_COOKIE);
    let mut ws = common::connect_with(addr, campaign.as_str(), Some(&cookie)).await;

    common::assert_closed_unauthenticated(&mut ws).await;
}

#[tokio::test]
async fn an_expired_session_signs_in_as_nobody() {
    let pool = common::memory_pool().await;
    let campaign = common::create_game(&pool, "g-expired").await.campaign_id;
    let addr = common::spawn_server(pool.clone()).await;
    let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;

    expire_every_session(&pool).await;

    assert_eq!(
        common::me(addr, Some(&cookie)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let mut ws = common::connect_with(addr, campaign.as_str(), Some(&cookie)).await;
    common::assert_closed_unauthenticated(&mut ws).await;
}

/// Each request a session authenticates moves its expiry out again, so a
/// session in use outlives the expiry it had when the request came in.
#[tokio::test]
async fn a_request_slides_the_session_s_expiry() {
    let pool = common::memory_pool().await;
    let addr = common::spawn_server(pool.clone()).await;
    let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;
    expire_every_session_in(&pool, Duration::from_millis(500)).await;

    assert_eq!(
        common::me(addr, Some(&cookie)).await.status(),
        StatusCode::OK
    );
    time::sleep(Duration::from_secs(1)).await;

    assert_eq!(
        common::me(addr, Some(&cookie)).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn signing_out_ends_the_session_and_clears_the_cookie() {
    let addr = common::spawn_server(common::memory_pool().await).await;
    let cookie = common::sign_in_over_http(addr, TEST_ACCOUNT).await;

    let response = sign_out(addr, Some(&cookie)).await;

    assert!(response.status().is_success(), "{}", response.status());
    let cleared = common::session_cookie(response.headers());
    assert_eq!(cleared, format!("{}=", auth::SESSION_COOKIE));
    assert_eq!(
        common::me(addr, Some(&cookie)).await.status(),
        StatusCode::UNAUTHORIZED,
        "the old cookie signs in as nobody"
    );
}

#[tokio::test]
async fn signing_out_without_a_session_succeeds() {
    let addr = common::serve_dev_auth(common::memory_pool().await, false).await;

    assert!(sign_out(addr, None).await.status().is_success());
}

/// A sign-in deletes every expired session, whoever's it was, and leaves the
/// live ones.
#[tokio::test]
async fn signing_in_sweeps_the_expired_sessions() {
    let pool = common::memory_pool().await;
    let addr = common::spawn_server(pool.clone()).await;
    common::sign_in_over_http(addr, TEST_ACCOUNT).await;
    expire_every_session(&pool).await;

    let live = common::sign_in_over_http(addr, TEST_ACCOUNT).await;
    assert_eq!(
        common::session_count(&pool).await,
        1,
        "the expired one went"
    );

    common::sign_in_over_http(addr, TEST_ACCOUNT).await;
    assert_eq!(common::session_count(&pool).await, 2, "the live one stayed");
    assert_eq!(common::me(addr, Some(&live)).await.status(), StatusCode::OK);
}

/// `POST /auth/sign-out` at `addr`, with `cookie` if there is one.
async fn sign_out(addr: SocketAddr, cookie: Option<&str>) -> Response {
    common::send_with_cookie(
        common::http().post(format!("http://{addr}/auth/sign-out")),
        cookie,
    )
    .await
}

/// End every session in `pool` now.
async fn expire_every_session(pool: &SqlitePool) {
    expire_every_session_in(pool, Duration::ZERO).await;
}

/// Set every session in `pool` to expire `from_now`: the stored-row edit that
/// stands in for the time passing.
async fn expire_every_session_in(pool: &SqlitePool, from_now: Duration) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after the epoch");
    let at = i64::try_from((now + from_now).as_millis()).expect("millis fit in i64");
    sqlx::query("UPDATE sessions SET expires_at = ?")
        .bind(at)
        .execute(pool)
        .await
        .expect("expire the sessions");
}

/// `POST /auth/dev` on `app` from a loopback `Host`, with the form `body`:
/// the response's status and `Location`.
async fn pick_on_dev_picker(app: &axum::Router, body: String) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/auth/dev")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .expect("build the request");
    let response = app.clone().oneshot(request).await.expect("a response");
    let location = response
        .headers()
        .get(header::LOCATION)
        .map(|location| location.to_str().expect("an ASCII Location").to_string())
        .unwrap_or_default();
    (response.status(), location)
}

#[tokio::test]
async fn the_dev_picker_carries_the_page_it_was_opened_from() {
    let app = common::dev_auth_app(common::memory_pool().await, common::REGISTRIES, true);

    let (_, _, page) = common::get(&app, "/auth/dev?return_to=%2Fgames%2Fabc", None).await;

    assert!(
        page.contains(r#"<input type="hidden" name="return_to" value="/games/abc">"#),
        "{page}"
    );
}

#[tokio::test]
async fn a_dev_sign_in_returns_to_the_page_it_started_from() {
    let pool = common::memory_pool().await;
    let id = common::test_account(&pool).await;
    let app = common::dev_auth_app(pool, common::REGISTRIES, true);

    let (status, location) =
        pick_on_dev_picker(&app, format!("account_id={id}&return_to=%2Fgames%2Fabc")).await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/games/abc");
}

/// A scheme-relative host, and a dot segment that normalizes to a path
/// starting `//`, which a browser would read back as a host.
#[tokio::test]
async fn a_dev_sign_in_to_a_path_off_this_site_lands_home() {
    let pool = common::memory_pool().await;
    let id = common::test_account(&pool).await;
    let app = common::dev_auth_app(pool, common::REGISTRIES, true);

    for return_to in ["%2F%2Fevil.com", "%2F.%2F%2Fevil.com%2Fgames%2Fabc"] {
        let (status, location) =
            pick_on_dev_picker(&app, format!("account_id={id}&return_to={return_to}")).await;

        assert_eq!(status, StatusCode::SEE_OTHER, "{return_to}");
        assert_eq!(location, "/", "{return_to}");
    }
}
