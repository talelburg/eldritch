//! Ready marks on the campaign page: each investigator's row shows whether
//! they are ready, their holder marks them or takes the mark back, and Start
//! waits for every mark and for the next scenario to be built, with a
//! checklist naming each reason.

use game_core::scenario::ScenarioId;
use leptos::task;
use protocol::campaign_page::CampaignPageView;
use protocol::{AccountId, ClientMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use super::{mount_page, tals_page_with};
use crate::common::{self, BoardHandle, YOU};
use crate::lobby::{click, sent, texts, DAISY, ROLAND, SAM};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

/// [`tals_page_with`] [`PICKS`], with Daisy's mark taken back.
fn daisy_not_ready() -> CampaignPageView {
    let mut view = tals_page_with(&PICKS);
    view.investigators[0].ready = false;
    view
}

/// Whether the creator's Start under `handle` is disabled.
fn start_disabled(handle: &BoardHandle) -> bool {
    common::one(&handle.root, ".campaign-page button.start")
        .dyn_into::<HtmlButtonElement>()
        .expect("a button")
        .disabled()
}

#[wasm_bindgen_test]
async fn each_row_shows_its_mark_and_only_the_holder_can_change_it() {
    let mut handle = mount_page(daisy_not_ready(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".seating-position .ready-mark"),
        ["Not ready", "Ready"]
    );
    assert_eq!(
        texts(&handle, ".seating-position button.set-ready"),
        ["Mark ready"],
        "Sam holds Daisy alone"
    );

    click(&handle, ".seating-position button.set-ready");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::SetReady {
            investigator,
            ready,
        } => assert_eq!((investigator.as_str(), ready), (DAISY, true)),
        other => panic!("expected a SetReady, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn start_waits_for_everyone_and_the_checklist_names_who_isnt_ready() {
    let handle = mount_page(daisy_not_ready(), YOU, false).await;

    assert!(start_disabled(&handle));
    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Daisy Walker isn't ready (Sam)."]
    );
    assert_eq!(
        texts(&handle, ".seating-position button.set-ready"),
        ["Take ready back"],
        "Tal holds Roland, who is ready"
    );
}

#[wasm_bindgen_test]
async fn every_other_member_sees_the_checklist_too() {
    let handle = mount_page(daisy_not_ready(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .waiting"),
        ["Waiting for Tal to start"]
    );
    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Daisy Walker isn't ready (Sam)."]
    );
}

#[wasm_bindgen_test]
async fn a_next_scenario_not_built_yet_disables_start_and_says_so() {
    let mut view = tals_page_with(&PICKS);
    view.scenario_id = ScenarioId::new("the-midnight-masks");
    view.scenario_built = false;
    let handle = mount_page(view, YOU, false).await;

    assert_eq!(
        texts(&handle, ".campaign-page .next-scenario"),
        ["Next: The Midnight Masks"]
    );
    assert!(start_disabled(&handle));
    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["The Midnight Masks isn't built yet."]
    );
}

#[wasm_bindgen_test]
async fn once_everyone_is_ready_and_the_scenario_built_start_is_enabled_with_no_checklist() {
    let handle = mount_page(tals_page_with(&PICKS), YOU, false).await;

    assert!(!start_disabled(&handle));
    assert!(texts(&handle, ".campaign-page .checklist").is_empty());
}
