//! A campaign page whose connection drops: it stays up, locked under the
//! banner, until the next first frame says what the campaign is at now.

use protocol::ServerMessage;
use wasm_bindgen_test::*;
use web::store::ConnStatus;

use super::{mount_page, tals_page_with};
use crate::common::{self, YOU};
use crate::lobby::connection::{connection_becomes, locked};
use crate::lobby::{texts, DAISY, ROLAND, SAM};

#[wasm_bindgen_test]
async fn a_dropped_campaign_page_stays_up_locked_under_the_banner() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM), (ROLAND, YOU)]), YOU, false).await;
    // One control of each part of the page: the header's, Start, and the
    // seating's.
    let controls = [
        ".campaign-page button.copy-link",
        ".campaign-page .more-menu-toggle",
        ".campaign-page button.start",
        ".campaign-page button.set-lead",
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
        assert_eq!(
            texts(&handle, ".campaign-page .position-pick"),
            ["Daisy Walker (Sam)", "Roland Banks (Tal)"],
            "the page is still up at {status:?}"
        );
    }
}

#[wasm_bindgen_test]
async fn the_page_that_scrolls_is_never_inert_itself() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), YOU, false).await;
    connection_becomes(&handle, ConnStatus::Reconnecting).await;
    common::assert_live(
        &common::one(&handle.root, ".campaign-page"),
        ".campaign-page",
    );
}

#[wasm_bindgen_test]
async fn reconnecting_unlocks_the_page_as_the_server_now_has_it() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM), (ROLAND, YOU)]), YOU, false).await;
    connection_becomes(&handle, ConnStatus::Reconnecting).await;

    // Tal reordered the seating from another tab while this one was away.
    let mut moved = tals_page_with(&[(ROLAND, YOU), (DAISY, SAM)]);
    moved.lead = Some(card_dsl::card_data::CardCode::new(DAISY));
    common::arrives(
        &handle,
        ServerMessage::CampaignPage {
            build: protocol::build_id().to_string(),
            you: YOU,
            view: moved,
            joined: false,
        },
    )
    .await;

    assert!(!locked(&handle, ".campaign-page button.start"));
    assert!(texts(&handle, ".lock-banner").is_empty());
    assert_eq!(
        texts(&handle, ".campaign-page .position-pick"),
        ["Roland Banks (Tal)", "Daisy Walker (Sam)"]
    );
}
