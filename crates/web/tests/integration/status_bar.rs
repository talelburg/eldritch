//! Headless render tests for the app status bar (status / rejection / New
//! game), which lives in the page header.
//!
//! wasm32-only.
#![cfg(target_arch = "wasm32")]

use leptos::prelude::{document, provide_context, RwSignal, Update};
use leptos::{mount, task};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::status_bar::StatusBarView;
use web::store::{ClientState, ConnStatus, Screen};
use web_sys::Element;

/// Mount `StatusBarView` against a fresh store; returns the store so a test can
/// drive `status`/`last_rejection`.
fn mount() -> RwSignal<ClientState> {
    let store = RwSignal::new(ClientState::default());
    mount::mount_to_body(move || {
        provide_context(store);
        leptos::view! { <StatusBarView/> }
    });
    store
}

#[wasm_bindgen_test]
async fn version_mismatch_status_renders_actionable_message() {
    let store = mount();
    store.update(|s| s.status = ConnStatus::VersionMismatch);
    task::tick().await;

    // Scope to the last mounted .status line (DOM accumulates across tests).
    let lines = document()
        .query_selector_all(".status")
        .expect("query_selector_all");
    let html = lines
        .item(lines.length() - 1)
        .expect("at least one .status line")
        .dyn_ref::<Element>()
        .expect("Element")
        .inner_html();

    assert!(
        html.contains("version mismatch"),
        "status line must name the version mismatch: {html}"
    );
    assert!(
        html.contains("restart the server"),
        "status line must tell the user what to do: {html}"
    );
}

#[wasm_bindgen_test]
async fn the_screen_names_the_status_while_the_connection_has_nothing_to_say() {
    let store = mount();
    for (screen, status, word) in [
        (Screen::Home, ConnStatus::Connecting, "no game"),
        (Screen::Lobby, ConnStatus::Connected, "in lobby"),
        (
            Screen::CampaignPage,
            ConnStatus::Connected,
            "between scenarios",
        ),
        (Screen::Lobby, ConnStatus::Reconnecting, "reconnecting"),
        (Screen::Board, ConnStatus::Connecting, "connecting"),
        (Screen::Board, ConnStatus::Connected, "connected"),
    ] {
        store.update(|s| {
            s.screen = screen;
            s.status = status.clone();
        });
        task::tick().await;

        // Scope to the last mounted .status line (DOM accumulates across tests).
        let lines = document()
            .query_selector_all(".status")
            .expect("query_selector_all");
        let line = lines
            .item(lines.length() - 1)
            .expect("at least one .status line")
            .text_content();
        assert_eq!(
            line,
            Some(format!("status: {word}")),
            "{screen:?} at {status:?}"
        );
    }
}

#[wasm_bindgen_test]
async fn status_bar_renders_a_new_game_button() {
    let _store = mount();
    task::tick().await;

    // Scope to the last mounted .status-bar (DOM accumulates across tests).
    let bars = document()
        .query_selector_all(".status-bar")
        .expect("query_selector_all");
    let last = bars
        .item(bars.length() - 1)
        .expect("at least one .status-bar")
        .dyn_into::<Element>()
        .expect("Element");
    assert!(
        last.query_selector(".new-game").expect("query").is_some(),
        "status bar must render a .new-game button"
    );
}
