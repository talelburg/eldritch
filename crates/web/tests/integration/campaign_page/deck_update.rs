//! Updating a deck on the campaign page: the holder's button on their
//! investigator's row, and the dialog it opens, which checks a deck, shows what
//! it would change and confirms it.
//!
//! The page is [`PICKS`]': Sam's Daisy, whose deck was imported from a link,
//! and Tal's Roland. The upgrade takes Magnifying Glass 01030 out, and puts
//! Magnifying Glass (1) 01040 and two Cryptic Research 01043 in.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use cards::decklist::{DeckNote, DeckWarning, ImportRefusal, UnplayableCard};
use game_core::engine::EngineOutcome;
use game_core::state::{GameStateBuilder, InvestigatorFate};
use game_core::test_support::seat;
use leptos::prelude::*;
use leptos::task;
use protocol::campaign_page::{CampaignPageRefusal, CampaignPageView};
use protocol::deck_update::{CheckNumber, CheckedDeck, DeckDifference, UpdateAnswer};
use protocol::lobby::DeckRefusal;
use protocol::{ClientMessage, ServerMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::store::{self, ConnStatus};
use web_sys::{HtmlButtonElement, HtmlInputElement};

use super::{mount_page, tals_page_with, used_page, PICKS};
use crate::common::{self, arrives, BoardHandle, YOU};
use crate::lobby::connection::connection_becomes;
use crate::lobby::{click, imported, sent, texts, DAISY, SAM};

/// The button on a row.
const UPDATE: &str = ".seating-position button.update-deck";

/// The link [`imported`] gives every deck.
const KEPT_LINK: &str = "https://arkham.build/deck/view/abc";

/// `sel` within the dialog.
fn dialog(sel: &str) -> String {
    format!(".update-dialog {sel}")
}

/// Sam's page of `view`, with Daisy's dialog open and its first check, if it
/// sent one, taken. Returns that check's number.
async fn opened(view: CampaignPageView) -> (BoardHandle, Option<CheckNumber>) {
    let mut handle = mount_page(view, SAM, false).await;
    let check = open(&mut handle).await;
    (handle, check)
}

/// Press the button on Daisy's row, and take the check it sent, if any.
async fn open(handle: &mut BoardHandle) -> Option<CheckNumber> {
    click(handle, UPDATE);
    task::tick().await;
    match handle.rx.try_recv() {
        Ok(ClientMessage::CheckDeckUpdate {
            check,
            investigator,
            pasted,
        }) => {
            assert_eq!(investigator.as_str(), DAISY);
            assert_eq!(pasted, None, "the link the campaign keeps");
            Some(check)
        }
        Ok(other) => panic!("expected a CheckDeckUpdate, got {other:?}"),
        Err(_) => None,
    }
}

/// [`opened`] on [`PICKS`]' page, whose Daisy has a link to check.
async fn opened_on_daisy() -> (BoardHandle, CheckNumber) {
    let (handle, check) = opened(tals_page_with(&PICKS)).await;
    (handle, check.expect("opening checked the link"))
}

/// Paste `text` into the dialog's box, press Check, and take what it sent.
async fn paste_and_check(handle: &mut BoardHandle, text: &str) -> (CheckNumber, Option<String>) {
    box_of(handle).set_value(text);
    click(handle, &dialog("button.check-deck"));
    task::tick().await;
    match sent(handle) {
        ClientMessage::CheckDeckUpdate { check, pasted, .. } => (check, pasted),
        other => panic!("expected a CheckDeckUpdate, got {other:?}"),
    }
}

/// The dialog's box.
fn box_of(handle: &BoardHandle) -> HtmlInputElement {
    common::one(&handle.root, &dialog("input.update-link"))
        .dyn_into()
        .expect("an input")
}

/// The upgrade, as a check of it answers, with `warnings`.
fn upgrade(warnings: Vec<DeckWarning>) -> UpdateAnswer {
    let mut deck = imported(DAISY, "Daisy, upgraded");
    deck.decklist.warnings = warnings;
    deck.decklist.taboo = Some(9);
    UpdateAnswer::Checked(CheckedDeck {
        deck,
        difference: DeckDifference {
            added: BTreeMap::from([(CardCode::new("01040"), 1), (CardCode::new("01043"), 2)]),
            removed: BTreeMap::from([(CardCode::new("01030"), 1)]),
        },
    })
}

/// The server answers the check numbered `check`, or its confirm.
async fn answers(handle: &BoardHandle, check: CheckNumber, answer: UpdateAnswer) {
    arrives(handle, ServerMessage::DeckUpdate { check, answer }).await;
}

/// The page of `view` arrives on Sam's socket.
async fn page_arrives(handle: &BoardHandle, view: CampaignPageView) {
    arrives(
        handle,
        ServerMessage::CampaignPage {
            build: protocol::build_id().to_string(),
            you: SAM,
            view,
            joined: false,
        },
    )
    .await;
}

/// Whether the dialog's button `class` is disabled.
fn disabled(handle: &BoardHandle, class: &str) -> bool {
    common::one(&handle.root, &dialog(&format!("button.{class}")))
        .dyn_into::<HtmlButtonElement>()
        .expect("a button")
        .disabled()
}

/// Whether the dialog is open.
fn is_open(handle: &BoardHandle) -> bool {
    !texts(handle, ".update-dialog").is_empty()
}

/// What the dialog lists as added, then as removed.
fn difference(handle: &BoardHandle) -> [Vec<String>; 2] {
    [
        texts(handle, &dialog(".cards-added li")),
        texts(handle, &dialog(".cards-removed li")),
    ]
}

#[wasm_bindgen_test]
async fn only_the_holder_is_offered_an_update_while_the_investigator_lives() {
    let handle = mount_page(used_page(), SAM, false).await;
    assert_eq!(texts(&handle, UPDATE), ["Update from arkham.build"]);
    let handle = mount_page(tals_page_with(&[PICKS[0]]), YOU, false).await;
    assert!(
        texts(&handle, UPDATE).is_empty(),
        "the creator doesn't update Sam's Daisy"
    );

    let mut sitting_out = used_page();
    sitting_out.investigators[0].sitting_out = true;
    let handle = mount_page(sitting_out, SAM, false).await;
    assert_eq!(texts(&handle, UPDATE).len(), 1, "sitting out");

    for fate in [InvestigatorFate::Killed, InvestigatorFate::Insane] {
        let mut view = used_page();
        view.investigators[0].fate = fate;
        let handle = mount_page(view, SAM, false).await;
        assert!(texts(&handle, UPDATE).is_empty(), "{fate:?}");
    }
}

#[wasm_bindgen_test]
async fn opening_checks_the_kept_link_at_once_and_says_so() {
    let (handle, _) = opened_on_daisy().await;

    assert_eq!(
        texts(&handle, &dialog("h2")),
        ["Update Daisy Walker's deck"]
    );
    assert_eq!(box_of(&handle).value(), KEPT_LINK);
    assert_eq!(
        texts(&handle, &dialog(".update-checking")),
        ["Checking arkham.build…"]
    );
    assert!(disabled(&handle, "use-deck"));
}

#[wasm_bindgen_test]
async fn a_deck_with_no_link_opens_on_an_empty_box_and_checks_what_is_pasted() {
    let mut view = tals_page_with(&PICKS);
    view.investigators[0].link = None;
    let (mut handle, check) = opened(view).await;

    assert_eq!(check, None, "there is nothing to check");
    assert_eq!(box_of(&handle).value(), "");
    assert!(texts(&handle, &dialog(".update-checking")).is_empty());
    assert!(disabled(&handle, "use-deck"));

    let link = "https://arkham.build/deck/view/elsewhere";
    let (_, pasted) = paste_and_check(&mut handle, link).await;
    assert_eq!(pasted.as_deref(), Some(link));
}

#[wasm_bindgen_test]
async fn the_difference_lists_each_card_with_its_count_and_its_level_above_zero() {
    let (handle, check) = opened_on_daisy().await;

    answers(&handle, check, upgrade(Vec::new())).await;

    assert_eq!(texts(&handle, &dialog(".deck-name")), ["Daisy, upgraded"]);
    assert_eq!(
        difference(&handle),
        [
            common::names(&["1× Magnifying Glass (1)", "2× Cryptic Research (4)"]),
            common::names(&["1× Magnifying Glass"]),
        ]
    );
    assert!(texts(&handle, &dialog(".update-checking")).is_empty());
    assert_eq!(
        texts(&handle, &dialog("button.use-deck")),
        ["Use this deck"]
    );
    assert!(!disabled(&handle, "use-deck"));
}

/// Warnings are the lobby's, and don't stop the update. A note isn't shown:
/// the lobby words it for Begin campaign.
#[wasm_bindgen_test]
async fn a_deck_with_warnings_says_them_and_reads_use_it_anyway() {
    let (handle, check) = opened_on_daisy().await;
    let mut answer = upgrade(vec![
        DeckWarning::Problem {
            problem: "too_few_cards".to_string(),
        },
        DeckWarning::TabooNotApplied,
    ]);
    if let UpdateAnswer::Checked(checked) = &mut answer {
        checked.deck.decklist.notes = vec![DeckNote::LitaLeftOut];
    }

    answers(&handle, check, answer).await;

    assert_eq!(
        texts(&handle, &dialog(".deck-warnings li")),
        [
            "arkham.build flags this deck: too few cards.",
            "Built on taboo list 9, which isn't applied yet: Elusive and Dr. Milan Christopher \
             play as printed.",
        ]
    );
    assert_eq!(
        texts(&handle, &dialog("button.use-deck")),
        ["Use it anyway"]
    );
    assert!(!disabled(&handle, "use-deck"));
    assert!(!texts(&handle, ".update-dialog")[0].contains("Lita"));
}

#[wasm_bindgen_test]
async fn using_the_deck_confirms_its_check_and_the_dialog_closes_once_confirmed() {
    let (mut handle, check) = opened_on_daisy().await;
    answers(&handle, check, upgrade(Vec::new())).await;

    click(&handle, &dialog("button.use-deck"));
    task::tick().await;

    match sent(&mut handle) {
        ClientMessage::ConfirmDeckUpdate {
            check: confirmed,
            investigator,
        } => assert_eq!((confirmed, investigator.as_str()), (check, DAISY)),
        other => panic!("expected a ConfirmDeckUpdate, got {other:?}"),
    }
    page_arrives(&handle, tals_page_with(&PICKS)).await;
    assert!(is_open(&handle), "someone else's change is no answer");
    for button in ["use-deck", "check-deck", "cancel-update"] {
        assert!(disabled(&handle, button), "{button} waits for the answer");
    }
    answers(&handle, check, UpdateAnswer::Confirmed).await;
    assert!(!is_open(&handle));
}

#[wasm_bindgen_test]
async fn cancelling_closes_the_dialog_and_sends_nothing() {
    let (mut handle, check) = opened_on_daisy().await;
    answers(&handle, check, upgrade(Vec::new())).await;

    click(&handle, &dialog("button.cancel-update"));
    task::tick().await;

    assert!(!is_open(&handle));
    assert!(handle.rx.try_recv().is_err());
}

/// Each refusal is in the dialog, in the lobby's words, and never under the add
/// box below it.
#[wasm_bindgen_test]
async fn a_refused_check_says_why_in_the_dialog_and_leaves_nothing_to_use() {
    let (mut handle, check) = opened_on_daisy().await;
    answers(&handle, check, upgrade(Vec::new())).await;
    let (check, _) = paste_and_check(&mut handle, KEPT_LINK).await;

    let unplayable = DeckRefusal::Import(ImportRefusal::Unplayable {
        cards: vec![
            UnplayableCard {
                code: CardCode::new("01040"),
                name: Some("Magnifying Glass".to_string()),
                count: 2,
            },
            UnplayableCard {
                code: CardCode::new("99999"),
                name: None,
                count: 1,
            },
        ],
    });
    answers(
        &handle,
        check,
        UpdateAnswer::Refused(CampaignPageRefusal::DeckRefused(unplayable)),
    )
    .await;

    assert_eq!(
        texts(&handle, &dialog(".deck-refusal p")),
        ["Eldritch can't play every card in this deck yet. Swap these out:"]
    );
    assert_eq!(
        texts(&handle, &dialog(".unplayable li")),
        ["2× Magnifying Glass", "1× 99999"]
    );
    assert_eq!(difference(&handle), [Vec::<String>::new(), Vec::new()]);
    assert!(disabled(&handle, "use-deck"));
    assert!(texts(&handle, ".add-investigator .deck-refusal").is_empty());
}

#[wasm_bindgen_test]
async fn a_confirm_refused_as_out_of_date_asks_for_a_new_check() {
    let (handle, check) = opened_on_daisy().await;
    answers(&handle, check, upgrade(Vec::new())).await;
    click(&handle, &dialog("button.use-deck"));
    task::tick().await;

    answers(
        &handle,
        check,
        UpdateAnswer::Refused(CampaignPageRefusal::CheckAgain),
    )
    .await;

    assert_eq!(
        texts(&handle, &dialog(".deck-refusal p")),
        ["Check the deck again before using it."]
    );
    assert!(disabled(&handle, "use-deck"));
    assert!(!disabled(&handle, "check-deck"));
}

/// Text that starts as JSON does but isn't a deck is refused unsent, and the
/// check it was pressed over no longer counts.
#[wasm_bindgen_test]
async fn pasted_text_that_isnt_a_deck_is_refused_in_the_dialog_unsent() {
    let (mut handle, check) = opened_on_daisy().await;
    box_of(&handle).set_value("{not a deck");
    click(&handle, &dialog("button.check-deck"));
    task::tick().await;

    assert!(handle.rx.try_recv().is_err());
    let not_a_deck = ["That isn't an arkham.build deck."];
    assert_eq!(texts(&handle, &dialog(".deck-refusal p")), not_a_deck);
    answers(&handle, check, upgrade(Vec::new())).await;
    assert_eq!(texts(&handle, &dialog(".deck-refusal p")), not_a_deck);
    assert!(disabled(&handle, "use-deck"));
}

/// Sam checks another link while the first check runs. The first answer isn't
/// the deck the server would apply, so it shows nothing.
#[wasm_bindgen_test]
async fn only_the_answer_to_the_latest_check_can_be_used() {
    let (mut handle, first) = opened_on_daisy().await;
    let (second, _) =
        paste_and_check(&mut handle, "https://arkham.build/deck/view/elsewhere").await;
    assert_ne!(first, second);

    answers(&handle, first, upgrade(Vec::new())).await;
    assert_eq!(texts(&handle, &dialog(".update-checking")).len(), 1);
    assert!(disabled(&handle, "use-deck"));

    answers(&handle, second, upgrade(Vec::new())).await;
    assert!(!disabled(&handle, "use-deck"));
}

#[wasm_bindgen_test]
async fn an_answer_to_a_closed_dialogs_check_is_ignored_by_one_opened_since() {
    let (mut handle, first) = opened_on_daisy().await;
    click(&handle, &dialog("button.cancel-update"));
    task::tick().await;
    answers(&handle, first, upgrade(Vec::new())).await;
    assert!(!is_open(&handle), "an answer opens nothing");

    let second = open(&mut handle).await.expect("it checks again");
    answers(&handle, first, upgrade(Vec::new())).await;
    assert!(disabled(&handle, "use-deck"));
    answers(&handle, second, upgrade(Vec::new())).await;
    assert!(!disabled(&handle, "use-deck"));
}

/// Tal presses Start while Sam reads: the board replaces the page, and a late
/// answer brings nothing back.
#[wasm_bindgen_test]
async fn the_dialog_closes_when_the_game_starts() {
    let (handle, check) = opened_on_daisy().await;

    let game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1))
        .build();
    let frame = common::hello_frame(protocol::build_id(), game, EngineOutcome::Done, Vec::new());
    handle.store.update(|s| {
        store::receive(s, handle.cards, &frame);
    });
    task::tick().await;
    answers(&handle, check, upgrade(Vec::new())).await;
    assert!(!is_open(&handle));

    page_arrives(&handle, used_page()).await;
    assert!(!is_open(&handle), "nor once the page is back");
}

#[wasm_bindgen_test]
async fn the_dialog_closes_once_the_investigator_isnt_this_accounts_to_update() {
    let mut handed_over = tals_page_with(&PICKS);
    handed_over.investigators[0].holder = YOU;
    let mut removed = tals_page_with(&PICKS);
    removed.investigators.remove(0);
    let mut ended = used_page();
    ended.ended = true;
    for view in [handed_over, removed, ended] {
        let (handle, _) = opened_on_daisy().await;
        page_arrives(&handle, view).await;
        assert!(!is_open(&handle));
    }
}

/// The dialog is about Daisy, not the row it was opened from.
#[wasm_bindgen_test]
async fn the_dialog_stays_on_its_investigator_when_the_seating_moves() {
    let (handle, _) = opened_on_daisy().await;
    let mut moved = tals_page_with(&PICKS);
    moved.investigators.swap(0, 1);

    page_arrives(&handle, moved).await;

    assert_eq!(
        texts(&handle, &dialog("h2")),
        ["Update Daisy Walker's deck"]
    );
}

/// The server keeps a checked deck with the connection that checked it, so a
/// new one has nothing to confirm, and never answers the old one's check.
#[wasm_bindgen_test]
async fn a_dropped_connection_ends_the_check_and_asks_for_a_new_one() {
    for answered in [false, true] {
        let (handle, check) = opened_on_daisy().await;
        if answered {
            answers(&handle, check, upgrade(Vec::new())).await;
        }

        connection_becomes(&handle, ConnStatus::Reconnecting).await;
        assert!(texts(&handle, &dialog(".update-checking")).is_empty());
        for button in ["use-deck", "check-deck"] {
            assert!(disabled(&handle, button), "{button}, answered: {answered}");
        }
        assert!(!disabled(&handle, "cancel-update"));

        page_arrives(&handle, tals_page_with(&PICKS)).await;
        assert_eq!(
            texts(&handle, &dialog(".deck-refusal p")),
            ["Check the deck again before using it."],
            "answered: {answered}"
        );
        assert!(disabled(&handle, "use-deck"));
        assert!(!disabled(&handle, "check-deck"));
    }
}
