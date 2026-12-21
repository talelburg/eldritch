//! The campaign page's header and banner: the lobby's members and invite
//! link, a ⋯ menu holding only Delete, for the creator, and the banner an
//! account sees on the opening that made it a member.

use wasm_bindgen_test::*;

use super::{mount_page, tals_page_with};
use crate::common::YOU;
use crate::lobby::{texts, CAMPAIGN_ID, DAISY, HEADER, SAM};
use crate::more_menu::open_menu;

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
async fn the_creators_menu_holds_only_delete() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), YOU, false).await;
    assert_eq!(open_menu(&handle, HEADER).await, ["Delete"]);
}

#[wasm_bindgen_test]
async fn a_member_who_is_not_the_creator_has_no_menu() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), SAM, false).await;
    assert!(
        texts(&handle, ".campaign-page .more-menu").is_empty(),
        "no Leave or Remove once the campaign has begun, so nothing to open"
    );
}

#[wasm_bindgen_test]
async fn opening_the_link_after_begin_says_the_new_member_watches() {
    let handle = mount_page(tals_page_with(&[(DAISY, YOU)]), SAM, true).await;
    assert_eq!(
        texts(&handle, ".campaign-page .joined-banner"),
        ["You've joined Tal's campaign. You can watch: investigators can't be added yet."]
    );
}

#[wasm_bindgen_test]
async fn a_member_who_was_already_one_sees_no_banner() {
    let handle = mount_page(tals_page_with(&[(DAISY, SAM)]), SAM, false).await;
    assert!(texts(&handle, ".campaign-page .joined-banner").is_empty());
}
