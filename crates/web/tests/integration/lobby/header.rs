//! The lobby's header: the members by display name, and the invite link with
//! its Copy button.

use wasm_bindgen_test::*;

use super::{mount_lobby, tals_lobby_with_sam, texts, CAMPAIGN_ID, SAM};
use crate::common::{self, YOU};

#[wasm_bindgen_test]
async fn the_header_lists_the_members_by_display_name() {
    let handle = mount_lobby(tals_lobby_with_sam(), SAM, false).await;
    assert_eq!(texts(&handle, ".lobby-member"), ["Tal", "Sam"]);
}

#[wasm_bindgen_test]
async fn the_header_shows_the_campaigns_link_with_a_copy_button() {
    let handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;

    let link = common::one(&handle.root, ".invite-link")
        .text_content()
        .unwrap_or_default();
    assert!(
        link.ends_with(&format!("/campaigns/{CAMPAIGN_ID}")) && link.starts_with("http"),
        "the link is this campaign's address under the page's origin: {link}"
    );
    assert_eq!(
        common::one(&handle.root, "button.copy-link")
            .text_content()
            .as_deref(),
        Some("Copy")
    );
}
