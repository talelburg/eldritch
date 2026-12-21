//! Ending a campaign: the creator's End campaign in the header's ⋯, once a
//! Start has happened, which asks first; and an ended campaign's page, which
//! says it has ended and offers no control.

use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen_test::*;

use super::mount_page;
use super::sitting_out::used_page;
use crate::common::{BoardHandle, YOU};
use crate::lobby::{click, sent, texts, HEADER, SAM};
use crate::more_menu::{choose, open_menu};

/// What the confirmation asks.
const ASKS: &str = "End the campaign for everyone? No more scenarios can be played.";

/// The question the open confirmation asks, if one is open.
fn asked(handle: &BoardHandle) -> Vec<String> {
    texts(handle, ".confirm-dialog .confirm-question")
}

#[wasm_bindgen_test]
async fn the_creator_ends_a_played_campaign_from_the_menu_once_confirmed() {
    let mut handle = mount_page(used_page(|record| record).view(), YOU, false).await;
    assert_eq!(
        open_menu(&handle, HEADER).await,
        [
            "Remove Sam",
            "Hand the creator's role to Sam",
            "End campaign",
            "Delete"
        ]
    );

    choose(&handle, HEADER, "End campaign").await;
    assert_eq!(asked(&handle), [ASKS]);
    assert!(handle.rx.try_recv().is_err(), "nothing is sent yet");

    click(&handle, ".confirm-dialog .confirm-end");
    task::tick().await;
    assert!(matches!(sent(&mut handle), ClientMessage::EndCampaign));
    assert!(asked(&handle).is_empty(), "the confirmation closes");
}

#[wasm_bindgen_test]
async fn cancelling_end_campaign_sends_nothing() {
    let mut handle = mount_page(used_page(|record| record).view(), YOU, false).await;
    open_menu(&handle, HEADER).await;
    choose(&handle, HEADER, "End campaign").await;

    click(&handle, ".confirm-dialog .confirm-cancel");
    task::tick().await;

    assert!(asked(&handle).is_empty(), "the confirmation closes");
    assert!(handle.rx.try_recv().is_err(), "nothing was sent");
}

#[wasm_bindgen_test]
async fn an_ended_campaign_says_so_and_offers_no_control() {
    let mut page = used_page(|record| record);
    page.end_campaign(YOU).expect("Tal may end it");
    for you in [YOU, SAM] {
        let handle = mount_page(page.view(), you, false).await;
        assert_eq!(
            texts(&handle, ".campaign-page .campaign-ended"),
            ["This campaign has ended."]
        );
        assert!(
            texts(
                &handle,
                ".campaign-page button:not(.more-menu-toggle):not(.copy-link)"
            )
            .is_empty(),
            "no Start, ready mark, Sit out or seating control"
        );
    }
    let handle = mount_page(page.view(), YOU, false).await;
    assert_eq!(open_menu(&handle, HEADER).await, ["Delete"]);
}
