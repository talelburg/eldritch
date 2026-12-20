//! Headless tests for `InPlayCardView`: a card whose
//! `CardInstance` anchor has an option glows and opens a menu that submits
//! `PickSingle`; an inert instance has no glow.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use futures::channel::mpsc::{self, UnboundedReceiver};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{ChoiceOption, EngineOutcome, OptionId, OptionTarget};
use game_core::state::{CardInPlay, CardInstanceId, InvestigatorId, Owner as CardOwner};
use game_core::test_support;
use leptos::prelude::*;
use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::card::InPlayCardView;
use web::interaction::PendingOptions;
use web::registry::provide_registries;
use web::store::ClientState;
use web::transport::OutboundTx;
use web_sys::{Element, HtmlElement};

use crate::common;

fn last_slot() -> Element {
    let slots = document().query_selector_all(".card-slot").expect("query");
    slots
        .item(slots.length() - 1)
        .and_then(|n| n.dyn_into::<Element>().ok())
        .expect("a .card-slot")
}

/// Mount `InPlayCardView` (Machete 01020, instance 3) with a store carrying
/// `outcome`, a derived `PendingOptions`, and a capturing channel.
async fn mount(outcome: EngineOutcome) -> UnboundedReceiver<ClientMessage> {
    let store = RwSignal::new(ClientState::default());
    store.update(|s| {
        s.outcome = Some(outcome);
        common::you_hold_every_investigator(s);
    });
    let (tx, rx) = mpsc::unbounded::<ClientMessage>();
    let tx_for_mount: OutboundTx = tx;
    let inst = CardInPlay::enter_play(
        CardCode::new("01020"),
        CardInstanceId(3),
        CardOwner::Investigator(InvestigatorId(1)),
    );
    mount_to_body(move || {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        provide_context(store);
        provide_context::<OutboundTx>(tx_for_mount.clone());
        let pending = Signal::derive(move || store.with(web::interaction::pending_options));
        provide_context(PendingOptions(pending));
        view! { <InPlayCardView instance=inst.clone()/> }
    });
    task::tick().await;
    rx
}

#[wasm_bindgen_test]
async fn activatable_in_play_card_opens_a_menu_and_submits() {
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "Activate")
            .at(OptionTarget::CardInstance(CardInstanceId(3)))],
    );
    let mut rx = mount(outcome).await;
    let slot = last_slot();
    assert!(slot.class_name().contains("actionable"), "slot glows");
    slot.query_selector(".menu-hit")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("a .menu-hit")
        .click();
    task::tick().await;
    let item = slot
        .query_selector(".context-menu .menu-item")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("a menu item");
    assert_eq!(item.text_content().unwrap_or_default(), "Activate");
    item.click();
    task::tick().await;
    let msg = rx.try_recv().expect("a frame after tick");
    match msg {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::PickSingle(OptionId(0))),
        other => panic!("expected ResolveInput, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn inert_in_play_card_has_no_glow() {
    // Option anchors to a different instance → this card stays inert.
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "Activate")
            .at(OptionTarget::CardInstance(CardInstanceId(99)))],
    );
    let _ = mount(outcome).await;
    assert!(!last_slot().class_name().contains("actionable"));
}
