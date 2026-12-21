//! Importing a deck: the box that picks a new investigator, a replace box on
//! each of your picks, a refused deck's reasons under the box that sent it,
//! and an imported deck listed on its pick for every member.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::{Decklist, UnplayableCard};
use cards::decks::WeaknessChoice;
use leptos::task;
use protocol::lobby::{DeckRefusal, ImportedDeck, LobbyRefusal, LobbyView};
use protocol::{ClientMessage, ServerMessage};
use serde_json::{json, Value};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::HtmlInputElement;

use super::{
    click, entry, mount_lobby, sent, tals_lobby_with_picks, tals_lobby_with_sam, texts, DAISY,
    ROLAND, SAM,
};
use crate::common::{self, arrives, BoardHandle, YOU};

/// The box that picks a new investigator, then `sel` within it.
fn new_box(sel: &str) -> String {
    format!(".new-investigator {sel}")
}

/// Paste `text` into the import box `sel` names and press its Import.
async fn paste_and_import(handle: &BoardHandle, sel: impl Fn(&str) -> String, text: &str) {
    common::one(&handle.root, &sel("input.import-deck"))
        .dyn_into::<HtmlInputElement>()
        .expect("an input")
        .set_value(text);
    click(handle, &sel("button.import"));
    task::tick().await;
}

/// `view` with `investigator`'s pick holding an imported deck named `name`
/// of Roland's .38 Special 01006 and two Knives 01086.
pub(super) fn with_imported(mut view: LobbyView, investigator: &str, name: &str) -> LobbyView {
    let pick = view
        .picks
        .iter_mut()
        .find(|pick| pick.investigator.as_str() == investigator)
        .expect("the investigator is picked");
    pick.weakness = WeaknessChoice::Random;
    pick.deck = Some(ImportedDeck {
        name: name.to_string(),
        link: Some("https://arkham.build/deck/view/abc".to_string()),
        decklist: Decklist {
            investigator: CardCode::new(investigator),
            cards: BTreeMap::from([(CardCode::new("01006"), 1), (CardCode::new("01086"), 2)]),
            taboo: None,
            notes: Vec::new(),
            warnings: Vec::new(),
        },
    });
    view
}

#[wasm_bindgen_test]
async fn a_link_in_the_new_investigator_box_is_sent_as_an_import() {
    let mut handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;

    paste_and_import(
        &handle,
        new_box,
        "  https://arkham.build/deck/view/2624938  ",
    )
    .await;

    match sent(&mut handle) {
        ClientMessage::Import { pasted, replaces } => {
            assert_eq!(pasted, "https://arkham.build/deck/view/2624938");
            assert_eq!(replaces, None);
        }
        other => panic!("expected an Import, got {other:?}"),
    }
}

/// A long guide or `meta` would take the message past the socket's 64 KiB
/// cap, so only what the server reads is sent.
#[wasm_bindgen_test]
async fn pasted_json_is_sent_with_only_the_fields_the_server_reads() {
    let mut handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;
    let exported = json!({
        "id": "abc",
        "investigator_code": "01002",
        "name": "Daisy",
        "slots": { "01002": 1, "01030": 2 },
        "sideSlots": { "01031": 1 },
        "meta": r#"{"alternate_front":"01002","intro_md":"a long intro"}"#,
        "taboo_id": 9,
        "problem": null,
        "description_md": "a very long guide",
    });

    paste_and_import(&handle, new_box, &exported.to_string()).await;

    let ClientMessage::Import { pasted, .. } = sent(&mut handle) else {
        panic!("expected an Import");
    };
    let pasted: Value = serde_json::from_str(&pasted).expect("JSON was sent");
    assert_eq!(
        pasted,
        json!({
            "investigator_code": "01002",
            "name": "Daisy",
            "slots": { "01002": 1, "01030": 2 },
            "meta": r#"{"alternate_front":"01002"}"#,
            "taboo_id": 9,
            "problem": null,
        })
    );
}

#[wasm_bindgen_test]
async fn pasted_text_that_starts_as_json_but_isnt_is_refused_without_sending() {
    let mut handle = mount_lobby(tals_lobby_with_sam(), YOU, false).await;

    paste_and_import(&handle, new_box, "{ \"slots\": ").await;

    assert!(handle.rx.try_recv().is_err(), "nothing was sent");
    assert_eq!(
        texts(&handle, &new_box(".deck-refusal p")),
        ["That isn't an arkham.build deck."]
    );
}

#[wasm_bindgen_test]
async fn a_refused_deck_lists_each_unplayable_card_under_the_box_that_sent_it() {
    let view = with_imported(tals_lobby_with_picks(&[(ROLAND, YOU)]), ROLAND, "Roland");
    let handle = mount_lobby(view, YOU, false).await;

    arrives(
        &handle,
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::DeckRefused {
                replaces: None,
                reason: DeckRefusal::Unplayable {
                    cards: vec![
                        UnplayableCard {
                            code: CardCode::new("01029"),
                            name: Some("Shotgun".to_string()),
                            count: 2,
                        },
                        UnplayableCard {
                            code: CardCode::new("99999"),
                            name: None,
                            count: 1,
                        },
                    ],
                },
            },
        },
    )
    .await;

    assert_eq!(
        texts(&handle, &new_box(".deck-refusal li")),
        ["2× Shotgun", "1× 99999"]
    );
    assert!(
        texts(&handle, &entry(ROLAND, ".deck-refusal")).is_empty(),
        "only under the box that sent it"
    );
    assert!(texts(&handle, ".toast").is_empty(), "not a toast");
}

#[wasm_bindgen_test]
async fn a_replace_boxs_refusal_shows_under_that_box() {
    let view = with_imported(tals_lobby_with_picks(&[(ROLAND, YOU)]), ROLAND, "Roland");
    let handle = mount_lobby(view, YOU, false).await;

    arrives(
        &handle,
        ServerMessage::LobbyRefused {
            reason: LobbyRefusal::DeckRefused {
                replaces: Some(CardCode::new(ROLAND)),
                reason: DeckRefusal::Unreachable { status: Some(503) },
            },
        },
    )
    .await;

    assert_eq!(
        texts(&handle, &entry(ROLAND, ".deck-refusal p")),
        ["arkham.build couldn't be reached (status 503), try again."]
    );
    assert!(texts(&handle, &new_box(".deck-refusal")).is_empty());
}

#[wasm_bindgen_test]
async fn a_deck_pasted_into_your_picks_replace_box_is_sent_to_replace_its_deck() {
    let view = with_imported(tals_lobby_with_picks(&[(ROLAND, YOU)]), ROLAND, "Roland");
    let mut handle = mount_lobby(view, YOU, false).await;

    paste_and_import(
        &handle,
        |sel| entry(ROLAND, sel),
        "https://arkham.build/deck/view/xyz",
    )
    .await;

    match sent(&mut handle) {
        ClientMessage::Import { pasted, replaces } => {
            assert_eq!(pasted, "https://arkham.build/deck/view/xyz");
            assert_eq!(replaces, Some(CardCode::new(ROLAND)));
        }
        other => panic!("expected an Import, got {other:?}"),
    }
}

/// An imported deck's basic weakness is drawn at Begin campaign, so its pick
/// offers no weakness choice.
#[wasm_bindgen_test]
async fn your_imported_pick_lists_its_deck_and_offers_no_weakness_choice() {
    let view = with_imported(tals_lobby_with_picks(&[(ROLAND, YOU)]), ROLAND, "My Roland");
    let handle = mount_lobby(view, YOU, false).await;

    assert_eq!(texts(&handle, &entry(ROLAND, ".deck-name")), ["My Roland"]);
    assert_eq!(
        texts(&handle, &entry(ROLAND, ".pool-deck li")),
        ["Roland's .38 Special", "2× Knife", "Random basic weakness"]
    );
    assert!(texts(&handle, &entry(ROLAND, "input.random-basic-weakness")).is_empty());
    assert_eq!(texts(&handle, &entry(ROLAND, "button.import")), ["Import"]);
}

#[wasm_bindgen_test]
async fn another_members_imported_pick_lists_its_deck_with_no_box() {
    let view = with_imported(tals_lobby_with_picks(&[(DAISY, SAM)]), DAISY, "Sam's Daisy");
    let handle = mount_lobby(view, YOU, false).await;

    assert_eq!(texts(&handle, &entry(DAISY, ".deck-name")), ["Sam's Daisy"]);
    assert_eq!(
        texts(&handle, &entry(DAISY, ".pool-deck li")),
        ["Roland's .38 Special", "2× Knife", "Random basic weakness"]
    );
    assert!(texts(&handle, &entry(DAISY, ".import-box")).is_empty());
}
