//! A lobby whose connection drops: it stays up, locked under the banner, until
//! the next first frame says what the game is at now.

use leptos::prelude::*;
use leptos::task;
use protocol::ServerMessage;
use wasm_bindgen_test::*;
use web::store::ConnStatus;

use super::{mount_lobby, tals_lobby_with_picks, tals_lobby_with_sam, texts, DAISY, SAM};
use crate::common::{self, BoardHandle, YOU};

/// Move `handle`'s connection to `status`, as the transport does when a socket
/// ends.
async fn connection_becomes(handle: &BoardHandle, status: ConnStatus) {
    handle.store.update(|s| s.status = status);
    task::tick().await;
}

/// Whether the lobby control `sel` sits in an `inert` wrapper.
fn locked(handle: &BoardHandle, sel: &str) -> bool {
    common::one(&handle.root, sel)
        .closest("[inert]")
        .expect("closest")
        .is_some()
}

#[wasm_bindgen_test]
async fn a_dropped_lobby_stays_up_locked_under_the_banner() {
    let handle = mount_lobby(tals_lobby_with_picks(&[(DAISY, SAM)]), YOU, false).await;
    // One control of each part of the page: the header's, and the seating's.
    let controls = [
        ".lobby button.copy-link",
        ".lobby .more-menu-toggle",
        ".lobby button.start",
    ];
    for sel in controls {
        assert!(!locked(&handle, sel), "{sel} is live while connected");
    }

    for (status, banner) in [
        (ConnStatus::Reconnecting, "Reconnecting…"),
        (ConnStatus::Restarting, "Server restarting…"),
        (
            ConnStatus::Failed,
            "Connection failed. Reload to try again.",
        ),
    ] {
        connection_becomes(&handle, status.clone()).await;
        for sel in controls {
            assert!(locked(&handle, sel), "{sel} is locked at {status:?}");
        }
        assert_eq!(texts(&handle, ".lock-banner"), [banner]);
    }
}

#[wasm_bindgen_test]
async fn the_page_that_scrolls_is_never_inert_itself() {
    let handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;
    connection_becomes(&handle, ConnStatus::Reconnecting).await;
    common::assert_live(&common::one(&handle.root, ".lobby"), ".lobby");
}

#[wasm_bindgen_test]
async fn reconnecting_unlocks_the_lobby_as_the_server_now_has_it() {
    let handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;
    connection_becomes(&handle, ConnStatus::Reconnecting).await;

    // Sam took Daisy while this client was away.
    common::arrives(
        &handle,
        ServerMessage::Lobby {
            build: protocol::build_id().to_string(),
            you: YOU,
            view: tals_lobby_with_picks(&[(DAISY, SAM)]),
            joined: false,
        },
    )
    .await;

    assert!(!locked(&handle, ".lobby button.start"));
    assert!(texts(&handle, ".lock-banner").is_empty());
    assert_eq!(
        texts(&handle, ".seating-position .position-pick"),
        ["Daisy Walker (Sam)", "", "", ""]
    );
}

#[wasm_bindgen_test]
async fn the_overlays_cover_a_lobby_that_stays_locked_behind_them() {
    let handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;
    for (status, overlay) in [
        (ConnStatus::SignedOut(vec![]), ".sign-in"),
        (ConnStatus::Unresumable, ".unresumable"),
        (ConnStatus::VersionMismatch, ".version-mismatch"),
    ] {
        connection_becomes(&handle, status.clone()).await;
        common::assert_live(&common::one(&handle.root, overlay), overlay);
        assert!(
            locked(&handle, ".lobby button.copy-link"),
            "the lobby is locked at {status:?}"
        );
        assert!(texts(&handle, ".lock-banner").is_empty(), "{status:?}");
    }
}
