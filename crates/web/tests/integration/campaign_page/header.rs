//! The campaign page's header and banner: the lobby's members and invite
//! link, and the banner an account sees on the opening that made it a member.
//! The header's ⋯ menu is `members.rs`'s.

use wasm_bindgen_test::*;

use super::{mount_page, tals_page_with};
use crate::common::YOU;
use crate::lobby::{texts, CAMPAIGN_ID, DAISY, SAM};

#[wasm_bindgen_test]
async fn the_header_names_the_members_and_the_link() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), SAM, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .lobby-member"),
        ["Tal", "Sam"]
    );
    let link = texts(&handle, ".campaign-page .invite-link");
    assert!(
        link.len() == 1 && link[0].ends_with(&format!("/campaigns/{CAMPAIGN_ID}")),
        "{link:?}"
    );
}

#[wasm_bindgen_test]
async fn opening_the_link_after_begin_says_the_new_member_watches() {
    let handle = mount_page(tals_page_with(&[(DAISY, YOU)]), SAM, true).await;
    assert_eq!(
        texts(&handle, ".campaign-page .joined-banner"),
        ["You've joined Tal's campaign. To play, add an investigator below."]
    );
}

#[wasm_bindgen_test]
async fn a_member_who_was_already_one_sees_no_banner() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), SAM, false).await;
    assert!(texts(&handle, ".campaign-page .joined-banner").is_empty());
}
