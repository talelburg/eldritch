//! Members and the creator on the campaign page (#1741): the header's ⋯ menu
//! holds Leave for a member, and for the creator Remove and the handover of
//! the creator's role for each other member, then Delete. Each row's Hand
//! over lists the members its investigator may go to, for their holder and
//! the creator.

use card_dsl::card_data::CardCode;
use protocol::{AccountId, ClientMessage};
use wasm_bindgen_test::*;

use super::{mount_page, tals_page_with};
use crate::common::YOU;
use crate::lobby::{sent, texts, DAISY, HEADER, ROLAND, SAM};
use crate::more_menu::{choose, open_menu};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

/// Where Daisy's row's Hand over sits: the first position.
const DAISYS_HAND_OVER: &str = ".seating-position:nth-child(1) .hand-over";

#[wasm_bindgen_test]
async fn the_creators_menu_removes_each_other_member_hands_the_role_on_and_deletes() {
    let handle = mount_page(tals_page_with(&PICKS), YOU, false).await;
    assert_eq!(
        open_menu(&handle, HEADER).await,
        ["Remove Sam", "Hand the creator's role to Sam", "Delete"],
        "no Leave: the creator stays until they hand the role on"
    );
}

#[wasm_bindgen_test]
async fn a_members_menu_has_leave_only() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;
    assert_eq!(open_menu(&handle, HEADER).await, ["Leave"]);
}

#[wasm_bindgen_test]
async fn leave_sends_leave_campaign() {
    let mut handle = mount_page(tals_page_with(&PICKS), SAM, false).await;
    open_menu(&handle, HEADER).await;

    choose(&handle, HEADER, "Leave").await;

    assert!(matches!(sent(&mut handle), ClientMessage::LeaveCampaign));
}

#[wasm_bindgen_test]
async fn remove_sends_remove_member_of_that_member() {
    let mut handle = mount_page(tals_page_with(&PICKS), YOU, false).await;
    open_menu(&handle, HEADER).await;

    choose(&handle, HEADER, "Remove Sam").await;

    assert!(matches!(
        sent(&mut handle),
        ClientMessage::RemoveMember { member } if member == SAM
    ));
}

#[wasm_bindgen_test]
async fn handing_the_creators_role_on_sends_it_to_that_member() {
    let mut handle = mount_page(tals_page_with(&PICKS), YOU, false).await;
    open_menu(&handle, HEADER).await;

    choose(&handle, HEADER, "Hand the creator's role to Sam").await;

    assert!(matches!(
        sent(&mut handle),
        ClientMessage::HandOverCreator { to } if to == SAM
    ));
}

/// Story 44: Sam hands Daisy to Tal from her row. Sam has no Hand over on
/// Tal's Roland.
#[wasm_bindgen_test]
async fn the_holder_hands_their_investigator_to_another_member() {
    let mut handle = mount_page(tals_page_with(&PICKS), SAM, false).await;
    assert_eq!(
        texts(&handle, ".seating-position .hand-over").len(),
        1,
        "Sam holds Daisy alone"
    );
    assert_eq!(open_menu(&handle, DAISYS_HAND_OVER).await, ["Tal"]);

    choose(&handle, DAISYS_HAND_OVER, "Tal").await;

    assert!(matches!(
        sent(&mut handle),
        ClientMessage::HandOver { investigator, to }
            if investigator == CardCode::new(DAISY) && to == YOU
    ));
}

#[wasm_bindgen_test]
async fn the_creator_may_hand_over_every_investigator() {
    let handle = mount_page(tals_page_with(&PICKS), YOU, false).await;
    assert_eq!(texts(&handle, ".seating-position .hand-over").len(), 2);
    assert_eq!(
        open_menu(&handle, DAISYS_HAND_OVER).await,
        ["Tal"],
        "every member but Daisy's holder"
    );
}

/// Story 45: Sam has left still holding Daisy. Her row says her holder has
/// left, and the creator can hand her to a member.
#[wasm_bindgen_test]
async fn an_investigator_whose_holder_left_says_so_and_the_creator_hands_them_on() {
    let mut view = tals_page_with(&PICKS);
    view.membership
        .members
        .retain(|member| member.account != SAM);
    let handle = mount_page(view, YOU, false).await;

    assert_eq!(
        texts(&handle, ".seating-position:nth-child(1) .position-pick"),
        ["Daisy Walker (holder has left)"]
    );
    assert_eq!(open_menu(&handle, DAISYS_HAND_OVER).await, ["Tal"]);
}
