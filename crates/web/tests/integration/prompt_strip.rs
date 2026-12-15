//! Headless tests for `PromptStrip`, one investigator's prompt strip, mounted
//! on its own: the dock renders it while their tab is open.
//!
//! What a strip carries is `web::option_home`'s, tested natively there. These
//! tests cover what only the browser shows: what each of its buttons submits,
//! and how it renders its heading and its labels.
#![cfg(target_arch = "wasm32")]

use std::collections::BTreeSet;

use futures::channel::mpsc::{self, UnboundedReceiver};
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, PickCount, Responder,
};
use game_core::state::investigator::InvestigatorId;
use game_core::state::{GameState, GameStateBuilder};
use game_core::test_support::{self, seat};
use leptos::prelude::*;
use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::interaction::MultiSelect;
use web::prompt_strip::PromptStrip;
use web::store::ClientState;
use web::transport::OutboundTx;
use web_sys::{Element, HtmlElement};

use crate::common;

/// Investigator 1, whom the `test_support` prompts ask.
const SEAT_ONE: InvestigatorId = InvestigatorId(1);

/// Mount [`SEAT_ONE`]'s `PromptStrip` with a store carrying `outcome`, a
/// `MultiSelect` whose `selected` starts as `preselected`, and a capturing
/// channel.
async fn mount(outcome: EngineOutcome, preselected: &[u32]) -> UnboundedReceiver<ClientMessage> {
    mount_with(None, outcome, preselected, SEAT_ONE).await
}

/// [`mount`], for the strip of `investigator`, with the store also holding
/// `game`, so the strip can name investigators.
async fn mount_with(
    game: Option<GameState>,
    outcome: EngineOutcome,
    preselected: &[u32],
    investigator: InvestigatorId,
) -> UnboundedReceiver<ClientMessage> {
    let store = RwSignal::new(ClientState::default());
    store.update(|s| {
        s.game = game;
        s.outcome = Some(outcome);
        common::you_hold_every_investigator(s);
    });
    let selected = RwSignal::new(preselected.iter().copied().collect::<BTreeSet<u32>>());
    let (tx, rx) = mpsc::unbounded::<ClientMessage>();
    let tx_for_mount: OutboundTx = tx;
    mount_to_body(move || {
        provide_context(store);
        provide_context::<OutboundTx>(tx_for_mount.clone());
        let active = Signal::derive(move || store.with(web::interaction::is_multi_select));
        provide_context(MultiSelect { active, selected });
        view! { <div class="strip-root"><PromptStrip investigator=investigator/></div> }
    });
    task::tick().await;
    rx
}

/// The last-mounted `.strip-root` wrapper — scopes queries to this test's mount so
/// DOM accumulation across tests can't shadow an "absence" assertion.
fn last_root() -> Element {
    let roots = document().query_selector_all(".strip-root").expect("query");
    roots
        .item(roots.length() - 1)
        .and_then(|n| n.dyn_into::<Element>().ok())
        .expect("a .strip-root")
}

fn last_strip() -> Element {
    last_root()
        .query_selector(".prompt-strip")
        .expect("query")
        .and_then(|n| n.dyn_into::<Element>().ok())
        .expect("a .prompt-strip")
}

fn click(sel: &str) {
    last_strip()
        .query_selector(sel)
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("element")
        .click();
}

#[wasm_bindgen_test]
async fn confirm_submits_the_selected_options() {
    let mut rx = mount(
        test_support::awaiting_commit_input("Commit", &[0, 1, 2]),
        &[0, 2],
    )
    .await;
    click(".confirm");
    task::tick().await;
    let msg = rx.try_recv().expect("a frame after tick");
    match msg {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(
            response,
            InputResponse::PickMultiple {
                selected: vec![OptionId(0), OptionId(2)]
            }
        ),
        other => panic!("expected PickMultiple, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn confirm_with_no_selection_submits_empty() {
    let mut rx = mount(test_support::awaiting_commit_input("Commit", &[0]), &[]).await;
    click(".confirm");
    task::tick().await;
    let msg = rx.try_recv().expect("a frame after tick");
    match msg {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::PickMultiple { selected: vec![] }),
        other => panic!("expected PickMultiple, got {other:?}"),
    }
}

#[wasm_bindgen_test]
async fn skippable_prompt_shows_pass_that_submits_skip() {
    let mut rx = mount(
        test_support::awaiting_skippable_commit_input("Commit", &[0]),
        &[],
    )
    .await;
    click(".pass");
    task::tick().await;
    let msg = rx.try_recv().expect("a frame after tick");
    match msg {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::Skip),
        other => panic!("expected Skip, got {other:?}"),
    }
}

/// A hand-size discard that must discard exactly one card, offering two.
fn discard_exactly_one() -> EngineOutcome {
    test_support::awaiting_request(
        InputRequest::pick_multiple(
            "Choose 1 card to discard",
            vec![
                ChoiceOption::new(OptionId(0), "Flashlight"),
                ChoiceOption::new(OptionId(1), "Knife"),
            ],
            PickCount::exactly(1),
        )
        .answered_by(Responder::Investigator(InvestigatorId(1))),
    )
}

fn confirm_disabled() -> bool {
    last_strip()
        .query_selector(".confirm")
        .expect("query")
        .expect("a Confirm")
        .has_attribute("disabled")
}

/// The engine rejects a discard of the wrong size, so Confirm holds until the
/// selection is one the count admits.
#[wasm_bindgen_test]
async fn confirm_holds_until_the_selection_is_the_count_asked() {
    let mut rx = mount(discard_exactly_one(), &[]).await;
    assert!(confirm_disabled(), "no card chosen of the one asked");
    click(".confirm");
    task::tick().await;
    assert!(rx.try_recv().is_err(), "a disabled Confirm submits nothing");

    let _rx = mount(discard_exactly_one(), &[0, 1]).await;
    assert!(confirm_disabled(), "two cards chosen of the one asked");

    let mut rx = mount(discard_exactly_one(), &[1]).await;
    assert!(!confirm_disabled(), "the one card asked is chosen");
    click(".confirm");
    task::tick().await;
    match rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(
            response,
            InputResponse::PickMultiple {
                selected: vec![OptionId(1)]
            }
        ),
        other => panic!("expected PickMultiple, got {other:?}"),
    }
}

/// An un-anchored `Confirm`'s fallback button submits `Confirm`.
#[wasm_bindgen_test]
async fn the_fallback_confirm_submits_confirm() {
    let mut rx = mount(
        test_support::awaiting_confirm_input("Something happened"),
        &[],
    )
    .await;
    click(".confirm");
    task::tick().await;
    match rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::Confirm),
        other => panic!("expected Confirm, got {other:?}"),
    }
}

/// A strip's option button submits it as a `PickSingle`. The fixture's two
/// options are un-anchored.
#[wasm_bindgen_test]
async fn an_option_submits_pick_single() {
    let outcome = test_support::awaiting_pick_single_input("Choose one");
    let mut rx = mount(outcome, &[]).await;
    click(".strip-option");
    task::tick().await;
    match rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::PickSingle(OptionId(0))),
        other => panic!("expected PickSingle, got {other:?}"),
    }
}

/// A strip option's label draws its card-text symbol token as the game's
/// glyph, and not as the bracketed token.
#[wasm_bindgen_test]
async fn a_symbol_token_in_an_option_label_renders_as_its_glyph() {
    let outcome = test_support::awaiting_pick_single_with(
        "Choose one",
        vec![ChoiceOption::new(OptionId(0), common::INTELLECT_LABEL)],
    );
    let _rx = mount(outcome, &[]).await;
    let option = common::one(&last_strip(), ".strip-option");
    common::assert_shows_intellect_label(&option, "");
}

/// A window several answer, offering investigator 2 and investigator 3 one
/// un-anchored reaction each.
fn offered_to_two_and_three() -> EngineOutcome {
    test_support::awaiting_request(
        InputRequest::pick_single(
            "You may trigger",
            vec![
                ChoiceOption::new(OptionId(0), "Two's reaction").offered_to(InvestigatorId(2)),
                ChoiceOption::new(OptionId(1), "Three's reaction").offered_to(InvestigatorId(3)),
            ],
        )
        .skippable()
        .answered_by(Responder::Several),
    )
}

/// The investigator a submitted frame names as answering.
fn answering(rx: &mut UnboundedReceiver<ClientMessage>) -> (InvestigatorId, InputResponse) {
    match rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action:
                PlayerAction::ResolveInput {
                    investigator,
                    response,
                },
            ..
        } => (investigator, response),
        other => panic!("expected ResolveInput, got {other:?}"),
    }
}

/// Investigator 2, asked first in [`offered_to_two_and_three`].
const TWO: InvestigatorId = InvestigatorId(2);
/// Investigator 3, asked second in [`offered_to_two_and_three`].
const THREE: InvestigatorId = InvestigatorId(3);

/// The game [`offered_to_two_and_three`] is asked in: investigators 2 and 3
/// seated.
fn two_and_three_seated() -> GameState {
    GameStateBuilder::new()
        .with_seat(seat(2))
        .with_seat(seat(3))
        .build()
}

/// In a window several answer, each investigator holding an option passes
/// separately (ADR 0019): each strip's Pass passes for its investigator.
#[wasm_bindgen_test]
async fn in_a_window_several_answer_each_pass_passes_for_its_investigator() {
    let game = two_and_three_seated();
    for investigator in [TWO, THREE] {
        let mut rx = mount_with(
            Some(game.clone()),
            offered_to_two_and_three(),
            &[],
            investigator,
        )
        .await;
        click(".pass");
        task::tick().await;
        assert_eq!(answering(&mut rx), (investigator, InputResponse::Skip));
    }
}

/// A strip is headed with the name of the investigator it answers for, so a
/// player holding two knows whose hand Agnes Baker's hand-size discard comes
/// from.
#[wasm_bindgen_test]
async fn a_strip_is_headed_with_its_investigators_name() {
    let agnes = InvestigatorId(1);
    let game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(agnes.0).as_card("01004"))
        .build();
    let discard = test_support::awaiting_request(
        InputRequest::pick_multiple(
            "Choose 1 card to discard",
            vec![ChoiceOption::new(OptionId(0), "Flashlight")],
            PickCount::exactly(1),
        )
        .answered_by(Responder::Investigator(agnes)),
    );
    let _rx = mount_with(Some(game), discard, &[], agnes).await;
    assert_eq!(
        common::texts_in(&last_strip(), ".strip-name"),
        ["Agnes Baker"]
    );
}
