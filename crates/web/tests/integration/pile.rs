//! A pile: its top card as its card image with a count, the pile list the
//! count opens, and the options anchored on Wendy's pile.
//!
//! Wendy Adams's discard pile is, bottom to top, Knife 01086 then Emergency
//! Cache 01088, so Emergency Cache is on top. Real corpus cards, so every name
//! and text below is the printed one, from
//! `data/arkhamdb-snapshot/pack/core/core.json`.
#![cfg(target_arch = "wasm32")]

use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{ChoiceOption, EngineOutcome, OptionTarget};
use game_core::state::{CardCode, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{self, location, seat};
use leptos::prelude::*;
use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::pile::Pile;
use web::registry::provide_cards;
use web_sys::{Element, KeyboardEvent, KeyboardEventInit};

use crate::common::{self, YOU};
use crate::tabs::{self, AGNES, ALEX, DAISY, ROLAND};

/// Knife: a Neutral asset, bottom of the pile.
const KNIFE: &str = "01086";
/// Emergency Cache: a Neutral event, on top.
const EMERGENCY_CACHE: &str = "01088";
/// The Study 01111.
const STUDY: LocationId = LocationId(10);

/// Mount a pile of `bottom_first` labelled "Discard", and return it.
async fn mount_pile(bottom_first: &[&str]) -> Element {
    let cards: Vec<CardCode> = bottom_first.iter().copied().map(CardCode::new).collect();
    mount_to_body(move || {
        provide_cards(&cards::TEST_REGISTRY);
        common::provide_stub_images();
        view! { <Pile cards=cards label="Discard" empty_text="empty"/> }
    });
    task::tick().await;
    common::last_mounted(".pile")
}

/// Wendy's pile: Emergency Cache on top of Knife.
async fn wendys_pile() -> Element {
    mount_pile(&[KNIFE, EMERGENCY_CACHE]).await
}

/// Click the pile's count control, and let the list open.
async fn open_list(pile: &Element) {
    common::click(&common::one(pile, ".pile-count"));
    task::tick().await;
}

/// Whether `pile`'s list is open.
fn list_open(pile: &Element) -> bool {
    pile.query_selector(".pile-list").expect("query").is_some()
}

/// Press `key` with the focus inside `pile`: the keydown bubbles up to the
/// window, as a real key press would.
async fn press(pile: &Element, key: &str) {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("a keyboard event");
    pile.dispatch_event(&event).expect("dispatch the key");
    task::tick().await;
}

#[wasm_bindgen_test]
async fn a_pile_shows_its_top_card_and_a_count() {
    let pile = wendys_pile().await;

    assert_eq!(common::text_of(&pile, ".zone-label"), "Discard");
    assert_eq!(
        common::text_of(&pile, ".pile-top .pile-card-name"),
        "Emergency Cache"
    );
    assert_eq!(common::text_of(&pile, ".pile-count"), "2");
    // The tile is a header: the printed text waits for a hover.
    let text = pile.text_content().unwrap_or_default();
    assert!(
        !text.contains("Knife"),
        "the card under the top shows: {text}"
    );
    assert!(!list_open(&pile), "the list opens only on a click");
}

#[wasm_bindgen_test]
async fn hovering_the_top_card_shows_its_printed_text() {
    let pile = wendys_pile().await;

    let text = common::hovered_popover(&common::one(&pile, ".pile-top")).await;
    // Emergency Cache: "Gain 3 resources."
    assert!(text.contains("Emergency Cache"), "{text}");
    assert!(text.contains("Gain 3 resources."), "{text}");
}

#[wasm_bindgen_test]
async fn the_count_opens_the_pile_list_top_first() {
    let pile = wendys_pile().await;

    open_list(&pile).await;
    assert_eq!(
        common::texts_in(&pile, ".pile-list .pile-card-name"),
        vec!["Emergency Cache", "Knife"]
    );
    // Read-only: the list offers nothing to click but its cards' text.
    assert!(
        pile.query_selector(".pile-list button")
            .expect("query")
            .is_none(),
        "the pile list carries a control"
    );
}

#[wasm_bindgen_test]
async fn a_card_in_the_list_shows_its_text_on_hover() {
    let pile = wendys_pile().await;
    open_list(&pile).await;

    let cards = pile
        .query_selector_all(".pile-list .pile-card")
        .expect("query");
    let knife = cards
        .item(1)
        .and_then(|n| n.dyn_into::<Element>().ok())
        .expect("a second card in the list");
    let text = common::hovered_popover(&knife).await;
    assert!(text.contains("Knife"), "{text}");
    assert!(text.contains("Fight."), "{text}");
}

#[wasm_bindgen_test]
async fn a_click_outside_closes_the_pile_list() {
    let pile = wendys_pile().await;
    open_list(&pile).await;
    assert!(list_open(&pile));

    common::click(&common::one(&pile, ".menu-backdrop"));
    task::tick().await;
    assert!(!list_open(&pile), "the list stayed open");
}

#[wasm_bindgen_test]
async fn escape_closes_the_pile_list() {
    let pile = wendys_pile().await;
    open_list(&pile).await;
    assert!(list_open(&pile));

    press(&pile, "Escape").await;
    assert!(!list_open(&pile), "the list stayed open");
}

#[wasm_bindgen_test]
async fn another_key_leaves_the_pile_list_open() {
    let pile = wendys_pile().await;
    open_list(&pile).await;

    press(&pile, "Enter").await;
    assert!(list_open(&pile), "a key other than Escape closed the list");
}

#[wasm_bindgen_test]
async fn an_empty_pile_reads_empty_and_cannot_be_opened() {
    let pile = mount_pile(&[]).await;

    assert_eq!(common::text_of(&pile, ".pile-empty"), "empty");
    assert!(
        pile.query_selector(".pile-count").expect("query").is_none(),
        "an empty pile offers a count control"
    );
    assert!(pile.query_selector(".pile-top").expect("query").is_none());
}

#[wasm_bindgen_test]
async fn every_investigators_tab_shows_their_discard_pile_to_every_account() {
    // Tal holds Roland and Agnes, Sam holds Daisy, and Alex is a viewer. Only
    // Daisy's pile has cards in it.
    let game = || {
        GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_location(location(STUDY).as_card("01111"))
            .with_seat(seat(ROLAND.0).as_card("01001").at(STUDY))
            .with_seat(seat(AGNES.0).as_card("01004").at(STUDY))
            .with_seat(
                seat(DAISY.0)
                    .as_card("01002")
                    .at(STUDY)
                    .discard([KNIFE, EMERGENCY_CACHE]),
            )
            .with_seating([ROLAND, DAISY, AGNES])
    };
    for you in [YOU, ALEX] {
        let handle = tabs::mount_table(you, game(), EngineOutcome::Done).await;
        for (name, top, count) in [
            ("Roland Banks", None, None),
            ("Daisy Walker", Some("Emergency Cache"), Some("2")),
            ("Agnes Baker", None, None),
        ] {
            common::click_tab(&handle.root, name).await;
            assert_eq!(
                common::texts_in(&handle.root, ".dock .pile-top .pile-card-name"),
                top.into_iter().map(String::from).collect::<Vec<_>>(),
                "{name}'s top card, as account {you:?} sees it"
            );
            assert_eq!(
                common::texts_in(&handle.root, ".dock .pile-count"),
                count.into_iter().map(String::from).collect::<Vec<_>>(),
                "{name}'s count, as account {you:?} sees it"
            );
            if top.is_none() {
                assert_eq!(
                    common::texts_in(&handle.root, ".dock .pile-empty"),
                    vec!["empty"]
                );
            }
        }
    }
}

/// Wendy Adams 01005.
const WENDY: InvestigatorId = InvestigatorId(1);
/// Wendy's Amulet 01014: *"You may play the topmost event in your discard pile
/// as if it were in your hand."*
const AMULET: &str = "01014";

/// Mount the board on Wendy's open turn, the Amulet in play and her discard
/// pile `bottom_first`, at the open-turn menu the engine builds for it. Return
/// the board and the prompt's options.
async fn wendys_turn(bottom_first: [&'static str; 2]) -> (common::BoardHandle, Vec<ChoiceOption>) {
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(STUDY).as_card("01111"))
        .with_seat(
            seat(WENDY.0)
                .as_card("01005")
                .at(STUDY)
                .in_play([AMULET])
                .discard(bottom_first),
        )
        .open_turn(WENDY)
        .build();
    // The engine's own prompt, so the anchor is the one it attaches.
    let seeded = test_support::TestSession::new(state, cards::TEST_REGISTRIES);
    let options = seeded.prompt().options.clone();
    let outcome = test_support::awaiting_request(seeded.prompt().clone());
    let handle = common::mount_board(
        common::hello(seeded.state().clone(), outcome),
        &cards::TEST_REGISTRY,
    )
    .await;
    (handle, options)
}

#[wasm_bindgen_test]
async fn the_amulet_play_is_chosen_on_wendys_top_card() {
    let (mut handle, options) = wendys_turn([KNIFE, EMERGENCY_CACHE]).await;
    let play = options
        .iter()
        .find(|o| o.target == Some(OptionTarget::DiscardPile(WENDY)))
        .expect("the engine offers the play on her discard pile");

    let top = common::one(&handle.root, ".dock .pile-top");
    assert!(
        top.class_name().contains("actionable"),
        "the top card glows"
    );
    assert_eq!(
        common::image_alts(&top, ".card-image > img"),
        vec!["Emergency Cache"],
        "the glowing top card is its card image"
    );
    common::click(&common::one(&top, ".menu-hit"));
    task::tick().await;
    let items = common::texts_in(&top, ".context-menu .menu-item");
    assert_eq!(items, vec!["Play Emergency Cache (Wendy's Amulet)"]);

    common::click(&common::one(&top, ".context-menu .menu-item"));
    task::tick().await;
    match handle.rx.try_recv().expect("the choice submitted a frame") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::PickSingle(play.id)),
        other => panic!("expected ResolveInput, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn with_a_non_event_on_top_wendys_pile_offers_nothing() {
    // Emergency Cache is an event, but Knife is on top of it.
    let (handle, _) = wendys_turn([EMERGENCY_CACHE, KNIFE]).await;

    let top = common::one(&handle.root, ".dock .pile-top");
    assert!(
        !top.class_name().contains("actionable"),
        "the top card glows"
    );
    assert!(
        top.query_selector(".menu-hit").expect("query").is_none(),
        "the top card opens a menu"
    );
}

/// The one card image `pile`'s top card shows in its slot.
fn top_image(pile: &Element) -> Element {
    common::one(pile, ".pile-top > .card-image > img")
}

#[wasm_bindgen_test]
async fn the_top_card_shows_its_card_image_named_for_the_card() {
    let pile = wendys_pile().await;

    let img = top_image(&pile);
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(
        src.starts_with(common::STUB_IMAGE_BASE),
        "from the provided base: {src}"
    );
    assert!(src.ends_with("/bundles/cards/01088.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Emergency Cache"));
}

#[wasm_bindgen_test]
async fn hovering_the_top_card_shows_its_card_image_at_native_size() {
    common::inject_style();
    let pile = wendys_pile().await;
    let top = common::one(&pile, ".pile-top");

    common::hover(&top).await;
    let img = common::one(&common::one(&top, ".popover"), "img");
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(src.ends_with("/bundles/cards/01088.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Emergency Cache"));
    assert_eq!(
        common::computed(&img, "width"),
        "300px",
        "ArkhamDB's 300 px"
    );
    common::unhover(&top).await;
}

#[wasm_bindgen_test]
async fn a_top_card_whose_image_fails_shows_its_name_and_hovers_its_card() {
    common::inject_style();
    let pile = wendys_pile().await;
    let top = common::one(&pile, ".pile-top");

    common::fail_image(&top_image(&pile)).await;
    let name = common::one(&top, ".pile-card-name");
    assert!(common::shown(&name), "the name stands in for the image");
    assert_eq!(name.text_content().as_deref(), Some("Emergency Cache"));
    assert!(!common::shown(&top_image(&pile)), "the broken image");

    common::hover(&top).await;
    let card = common::one(&common::one(&top, ".popover"), ".card");
    assert!(
        common::shown(&card),
        "the whole card stands in for the image"
    );
    assert_eq!(common::text_of(&card, ".card-name"), "Emergency Cache");
    common::unhover(&top).await;
}

#[wasm_bindgen_test]
async fn the_pile_list_shows_every_card_as_its_card_image_top_first() {
    let pile = wendys_pile().await;

    open_list(&pile).await;
    assert_eq!(
        common::image_alts(&pile, ".pile-list .pile-card > .card-image > img"),
        vec!["Emergency Cache", "Knife"]
    );
    let imgs = pile
        .query_selector_all(".pile-list .pile-card > .card-image > img")
        .expect("query");
    let srcs: Vec<String> = (0..imgs.length())
        .filter_map(|i| imgs.item(i))
        .filter_map(|n| n.dyn_into::<Element>().ok())
        .map(|img| img.get_attribute("src").unwrap_or_default())
        .collect();
    assert!(srcs[0].ends_with("/bundles/cards/01088.png"), "{srcs:?}");
    assert!(srcs[1].ends_with("/bundles/cards/01086.png"), "{srcs:?}");
}

#[wasm_bindgen_test]
async fn an_empty_pile_stays_visibly_empty() {
    common::inject_style();
    let pile = mount_pile(&[]).await;

    assert!(
        common::shown(&common::one(&pile, ".pile-empty")),
        "the empty pile shows nothing"
    );
    assert!(
        pile.query_selector("img").expect("query").is_none(),
        "an empty pile shows a card image"
    );
}

/// Ghoul Priest 01116: an enemy worth Victory 2.
const GHOUL_PRIEST: &str = "01116";

#[wasm_bindgen_test]
async fn the_victory_display_shows_its_top_cards_image_and_its_total() {
    let cards = vec![CardCode::new(GHOUL_PRIEST)];
    mount_to_body(move || {
        provide_cards(&cards::TEST_REGISTRY);
        common::provide_stub_images();
        view! {
            <Pile cards=cards label="Victory display" empty_text="—" victory_points=2/>
        }
    });
    task::tick().await;
    let pile = common::last_mounted(".pile");

    let img = top_image(&pile);
    let src = img.get_attribute("src").unwrap_or_default();
    assert!(src.ends_with("/bundles/cards/01116.png"), "{src}");
    assert_eq!(img.get_attribute("alt").as_deref(), Some("Ghoul Priest"));
    assert_eq!(common::text_of(&pile, ".pile-total"), "VP 2");
}

#[wasm_bindgen_test]
async fn the_count_is_a_badge_on_the_top_cards_corner() {
    common::inject_style();
    let pile = wendys_pile().await;

    let count = common::one(&pile, ".pile-count");
    assert!(
        count.class_list().contains("corner-badge"),
        "the count wears the badge look: {}",
        count.class_name()
    );
    let image = top_image(&pile).get_bounding_client_rect();
    let badge = count.get_bounding_client_rect();
    let (x, y) = (
        badge.left() + badge.width() / 2.0,
        badge.top() + badge.height() / 2.0,
    );
    assert!(
        (image.left() + image.width() / 2.0..=image.right()).contains(&x)
            && (image.top() + image.height() / 2.0..=image.bottom()).contains(&y),
        "the badge's centre ({x}, {y}) sits in the image's bottom-right quarter {image:?}"
    );
}
