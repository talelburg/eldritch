//! Sitting out and returning on the campaign page: a row for each
//! investigator, sitting out, killed and insane included; the holder's and the
//! creator's Sit out and Return; and the lead's ★ only among those playing.

use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::{CampaignRecord, InvestigatorFate};
use leptos::task;
use protocol::campaign_page::{CampaignInvestigator, CampaignPage, CampaignPageView};
use protocol::{AccountId, ClientMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlButtonElement;

use super::{mount_page, tals_begun_page};
use crate::common::{self, BoardHandle, YOU};
use crate::lobby::{click, sent, texts, DAISY, ROLAND, SAM};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

/// The page of [`PICKS`] after its first Start, both used, read back with
/// the record `edit` makes of the one Begin campaign dealt.
pub(crate) fn used_page(edit: impl FnOnce(CampaignRecord) -> CampaignRecord) -> CampaignPage {
    let begun = tals_begun_page(&PICKS);
    let view = begun.view();
    CampaignPage::new(
        view.scenario_id,
        view.scenario_built,
        view.membership,
        view.investigators
            .into_iter()
            .map(|seated| CampaignInvestigator {
                first_seated_for: Some(ScenarioId::new("the-gathering")),
                ..seated
            })
            .collect(),
        view.lead,
        edit(begun.record().clone()),
    )
}

/// [`used_page`] with the record Begin campaign dealt, after `account` sat
/// `investigator` out.
fn sat_out(account: AccountId, investigator: &str) -> CampaignPageView {
    let mut page = used_page(|record| record);
    page.sit_out(account, &CardCode::new(investigator))
        .expect("they may sit them out");
    page.view()
}

/// `record` with Daisy's fate `fate`.
fn daisy_was(fate: InvestigatorFate) -> impl FnOnce(CampaignRecord) -> CampaignRecord {
    move |record| {
        let daisy = CardCode::new(DAISY);
        let mut entry = record.investigator_entry(&daisy);
        entry.fate = fate;
        record.with_investigator(daisy, entry)
    }
}

/// The button `selector` matches under `handle`, which there must be one of.
fn button(handle: &BoardHandle, selector: &str) -> HtmlButtonElement {
    common::one(&handle.root, selector)
        .dyn_into::<HtmlButtonElement>()
        .expect("a button")
}

#[wasm_bindgen_test]
async fn the_holder_can_sit_their_used_investigator_out() {
    let mut handle = mount_page(used_page(|record| record).view(), SAM, false).await;

    assert_eq!(
        texts(&handle, ".seating-position button.sit-out"),
        ["Sit out"],
        "Sam holds Daisy alone"
    );
    click(&handle, ".seating-position button.sit-out");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::SitOut { investigator } => assert_eq!(investigator.as_str(), DAISY),
        other => panic!("expected a SitOut, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn the_creator_can_sit_anyone_out() {
    let handle = mount_page(used_page(|record| record).view(), YOU, false).await;
    assert_eq!(
        texts(&handle, ".seating-position button.sit-out"),
        ["Sit out", "Sit out"]
    );
}

#[wasm_bindgen_test]
async fn an_investigator_not_used_yet_has_no_sit_out() {
    let handle = mount_page(super::tals_page_with(&PICKS), YOU, false).await;
    assert!(texts(&handle, ".seating-position button.sit-out").is_empty());
}

#[wasm_bindgen_test]
async fn a_row_sitting_out_says_so_has_no_ready_mark_and_offers_return() {
    let mut handle = mount_page(sat_out(SAM, DAISY), SAM, false).await;

    assert_eq!(texts(&handle, ".seating-position .status"), ["Sitting out"]);
    assert_eq!(
        texts(&handle, ".seating-position .ready-mark"),
        ["Ready"],
        "only Roland, who plays, has a mark"
    );
    assert!(texts(&handle, ".seating-position button.sit-out").is_empty());
    click(&handle, ".seating-position button.return-to-play");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::ReturnToPlay { investigator } => {
            assert_eq!(investigator.as_str(), DAISY);
        }
        other => panic!("expected a ReturnToPlay, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn the_lead_is_shown_only_among_those_playing() {
    let handle = mount_page(sat_out(SAM, DAISY), YOU, false).await;

    assert_eq!(
        texts(&handle, ".seating-position.lead .position-pick"),
        ["Roland Banks (Tal)"],
        "Daisy led, and sat out"
    );
    assert!(
        texts(&handle, ".seating-position button.set-lead").is_empty(),
        "Roland leads, and Daisy can't while she sits out"
    );
}

#[wasm_bindgen_test]
async fn a_killed_or_insane_investigator_stays_a_row_and_cant_return() {
    for (fate, words) in [
        (InvestigatorFate::Killed, "Killed"),
        (InvestigatorFate::Insane, "Driven insane"),
    ] {
        let handle = mount_page(used_page(daisy_was(fate)).view(), YOU, false).await;

        assert_eq!(
            texts(&handle, ".seating-position .position-pick"),
            ["Daisy Walker (Sam)", "Roland Banks (Tal)"]
        );
        assert_eq!(texts(&handle, ".seating-position .position-fate"), [words]);
        assert!(
            texts(&handle, ".seating-position .status").is_empty(),
            "the fate alone says they don't play"
        );
        assert!(texts(&handle, ".seating-position button.return-to-play").is_empty());
        assert_eq!(
            texts(&handle, ".seating-position button.sit-out"),
            ["Sit out"],
            "only Roland, who plays"
        );
        assert_eq!(
            texts(&handle, ".seating-position.lead .position-pick"),
            ["Roland Banks (Tal)"]
        );
    }
}

#[wasm_bindgen_test]
async fn with_nobody_playing_start_waits_and_the_checklist_says_so() {
    let mut page = used_page(|record| record);
    for investigator in [DAISY, ROLAND] {
        page.sit_out(YOU, &CardCode::new(investigator))
            .expect("the creator sits anyone out");
    }
    let handle = mount_page(page.view(), YOU, false).await;

    assert!(button(&handle, ".campaign-page button.start").disabled());
    assert_eq!(
        texts(&handle, ".campaign-page .checklist li"),
        ["Nobody is playing."]
    );
    assert!(texts(&handle, ".seating-position.lead").is_empty());
}
