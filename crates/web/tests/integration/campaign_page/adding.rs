//! Adding and removing investigators on the campaign page (#1739): every
//! member's add box, with the investigators not yet used beside it, a refused
//! deck under it, Remove on an investigator not used yet, and the weakness
//! card on a row until the investigator's first Start.

use game_core::scenario::ScenarioId;
use leptos::task;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::lobby::DeckRefusal;
use protocol::{AccountId, ClientMessage, ServerMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlInputElement;

use super::{mount_page, tals_page_with};
use crate::common::{self, arrives, BoardHandle, YOU};
use crate::lobby::{click, sent, texts, AGNES, DAISY, ROLAND, SAM, SKIDS};

/// Sam's Daisy, then Tal's Roland: Daisy leads.
const PICKS: [(&str, AccountId); 2] = [(DAISY, SAM), (ROLAND, YOU)];

/// `sel` within the add box.
fn add_box(sel: &str) -> String {
    format!(".add-investigator {sel}")
}

/// Paste `text` into the add box and press its Import.
async fn paste_and_add(handle: &BoardHandle, text: &str) {
    common::one(&handle.root, &add_box("input.import-deck"))
        .dyn_into::<HtmlInputElement>()
        .expect("an input")
        .set_value(text);
    click(handle, &add_box("button.import"));
    task::tick().await;
}

/// [`PICKS`]' page once a Start has seated them both.
fn used_page() -> CampaignPageView {
    let mut view = tals_page_with(&PICKS);
    for seated in &mut view.investigators {
        seated.first_seated_for = Some(ScenarioId::new("the-gathering"));
    }
    view
}

#[wasm_bindgen_test]
async fn a_link_in_the_add_box_is_sent_as_an_add_investigator() {
    let mut handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    paste_and_add(&handle, "  https://arkham.build/deck/view/2624949  ").await;

    match sent(&mut handle) {
        ClientMessage::AddInvestigator { pasted } => {
            assert_eq!(pasted, "https://arkham.build/deck/view/2624949");
        }
        other => panic!("expected an AddInvestigator, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn the_investigators_not_yet_used_are_listed_beside_the_add_box() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    let [hint] = texts(&handle, &add_box(".not-yet-used"))
        .try_into()
        .unwrap_or_else(|texts: Vec<String>| panic!("one hint, got {texts:?}"));
    for name in ["O'Toole", "Agnes Baker", "Wendy Adams"] {
        assert!(hint.contains(name), "{name} in {hint:?}");
    }
    for name in ["Daisy Walker", "Roland Banks"] {
        assert!(!hint.contains(name), "{name} is in the campaign: {hint:?}");
    }
}

#[wasm_bindgen_test]
async fn a_refused_deck_shows_under_the_add_box() {
    let handle = mount_page(tals_page_with(&PICKS), SAM, false).await;

    arrives(
        &handle,
        ServerMessage::CampaignPageRefused {
            reason: CampaignPageRefusal::DeckRefused(DeckRefusal::NotADeck),
        },
    )
    .await;

    assert_eq!(
        texts(&handle, &add_box(".deck-refusal p")),
        ["That isn't an arkham.build deck."]
    );
}

#[wasm_bindgen_test]
async fn a_deck_for_an_investigator_already_used_is_refused_in_the_toast() {
    let handle = mount_page(used_page(), SAM, false).await;

    arrives(
        &handle,
        ServerMessage::CampaignPageRefused {
            reason: CampaignPageRefusal::Used {
                investigator: card_dsl::card_data::CardCode::new(ROLAND),
            },
        },
    )
    .await;

    assert_eq!(
        texts(&handle, ".toast"),
        ["Roland Banks has played in this campaign already, so can't be added again."]
    );
}

#[wasm_bindgen_test]
async fn with_four_playing_the_add_box_says_why_in_its_place() {
    let view = tals_page_with(&[(DAISY, SAM), (ROLAND, YOU), (SKIDS, SAM), (AGNES, YOU)]);
    let handle = mount_page(view, SAM, false).await;

    assert!(texts(&handle, &add_box("button.import")).is_empty());
    assert_eq!(
        texts(&handle, &add_box(".control-reason")),
        ["Four investigators are playing already."]
    );
}

#[wasm_bindgen_test]
async fn the_holder_and_the_creator_remove_an_investigator_not_used_yet() {
    let mut handle = mount_page(tals_page_with(&PICKS), SAM, false).await;
    assert_eq!(
        texts(&handle, ".seating-position button.remove-investigator"),
        ["Remove"],
        "Sam holds Daisy alone"
    );
    click(&handle, ".seating-position button.remove-investigator");
    task::tick().await;
    match sent(&mut handle) {
        ClientMessage::RemoveInvestigator { investigator } => {
            assert_eq!(investigator.as_str(), DAISY);
        }
        other => panic!("expected a RemoveInvestigator, got {other:?}"),
    }

    let handle = mount_page(tals_page_with(&PICKS), YOU, false).await;
    assert_eq!(
        texts(&handle, ".seating-position button.remove-investigator").len(),
        2,
        "the creator may remove either"
    );
}

#[wasm_bindgen_test]
async fn a_used_investigator_has_no_remove() {
    let handle = mount_page(used_page(), YOU, false).await;
    assert!(texts(&handle, ".seating-position button.remove-investigator").is_empty());
}

/// Story 23: the weakness Begin campaign dealt shows on each row as a small
/// card until the investigator's first Start.
#[wasm_bindgen_test]
async fn each_rows_weakness_shows_until_the_first_start() {
    let view = tals_page_with(&PICKS);
    let dealt: Vec<String> = view
        .investigators
        .iter()
        .flat_map(|seated| view.records[&seated.investigator].basic_weaknesses.clone())
        .map(|code| names_of(&code))
        .collect();
    assert_eq!(dealt.len(), 2, "Begin dealt each one");
    let handle = mount_page(view, SAM, false).await;

    let shown: Vec<String> = (0..2)
        .map(|position| {
            common::one(
                &handle.root,
                &format!(
                    ".seating-position:nth-child({}) .position-weakness",
                    position + 1
                ),
            )
            .get_attribute("title")
            .unwrap_or_default()
        })
        .collect();
    assert_eq!(shown, dealt);

    let handle = mount_page(used_page(), SAM, false).await;
    assert!(
        texts(&handle, ".position-weakness").is_empty(),
        "gone once a Start seated them"
    );
}

/// The printed name of the card `code`.
fn names_of(code: &card_dsl::card_data::CardCode) -> String {
    cards::REGISTRY
        .metadata_for(code)
        .map(|meta| meta.name.clone())
        .expect("a corpus card")
}
