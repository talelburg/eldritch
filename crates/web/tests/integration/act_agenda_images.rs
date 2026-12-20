//! The current act and agenda as card images: each shows `ArkhamDB`'s scan of
//! the side the client shows, its front, or its back side while its advance
//! resolves, named for that side. The agenda's doom is a corner badge. The
//! agenda's doom threshold and the act's clue requirement are printed on the
//! image, so only the header card each falls back to states them. A card
//! whose image fails falls back to that header card.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert `src` and `alt`, and fire `error` themselves to drive the
//! fallback.
//! Real corpus cards throughout, named as `core.json` prints them.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::state::{
    AdvanceDeck, AdvanceReverseFrame, AdvanceStep, AdvanceTrigger, Continuation, GameState,
    GameStateBuilder,
};
use game_core::test_support;
use leptos::prelude::*;
use leptos::task;
use wasm_bindgen_test::*;
use web::registry::provide_registries;
use web::scenario_row;
use web_sys::Element;

use crate::common;

/// Act 1a, "Trapped": 2 clues per investigator.
const TRAPPED: &str = "01108";
/// Agenda 1a, "What's Going On?!": doom threshold 3; its back side is
/// "A Lapse in Time".
const WHATS_GOING_ON: &str = "01105";
/// Act 2a, "The Barrier"; its back side is "Breaking the Barrier".
const THE_BARRIER: &str = "01109";

/// Trapped and What's Going On?! as the current act and agenda, one
/// investigator seated, `doom` on the agenda.
fn the_gathering_opens(doom: u8) -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(test_support::seat(1))
        .with_act_deck([TRAPPED])
        .with_agenda_deck([WHATS_GOING_ON])
        .with_agenda_doom(doom)
        .build()
}

/// Mount the scenario row for `state` and return it.
async fn mount_row(state: GameState) -> Element {
    common::inject_style();
    mount_to_body(move || {
        provide_registries(cards::TEST_REGISTRIES);
        common::provide_stub_images();
        scenario_row::scenario_row_view(&state)
    });
    task::tick().await;
    common::last_mounted(".scenario-row")
}

/// Mount the row with `deck`'s only card, `code`, mid-advance at `step`, as
/// the engine leaves it with an `AdvanceReverse` frame on the stack.
async fn mount_advancing(deck: AdvanceDeck, code: &str, step: AdvanceStep) -> Element {
    let builder = GameStateBuilder::new().with_registries(cards::TEST_REGISTRIES);
    let mut state = match deck {
        AdvanceDeck::Agenda => builder.with_agenda_deck([code]),
        AdvanceDeck::Act => builder.with_act_deck([code]),
    }
    .build();
    state.continuations =
        test_support::from_frames_unchecked(state.continuations.iter().cloned().chain([
            Continuation::AdvanceReverse(AdvanceReverseFrame {
                deck,
                from: 0,
                leaving_code: CardCode::new(code),
                step,
                trigger: AdvanceTrigger::Forced,
            }),
        ]));
    mount_row(state).await
}

/// The card image in `row`'s act or agenda card (`.card--act`/`.card--agenda`).
fn image_of(row: &Element, card: &str) -> Element {
    common::one(row, &format!("{card} > .card-image--slot > img"))
}

#[wasm_bindgen_test]
async fn the_act_and_agenda_are_their_front_card_images() {
    let row = mount_row(the_gathering_opens(1)).await;
    common::assert_card_image(
        &image_of(&row, ".card--agenda"),
        "01105.png",
        "What's Going On?!",
    );
    common::assert_card_image(&image_of(&row, ".card--act"), "01108.png", "Trapped");
    // Both are printed landscape.
    for card in [".card--agenda", ".card--act"] {
        let wrapper = common::one(&row, &format!("{card} > .card-image--slot"));
        assert!(
            wrapper.class_name().contains("card-image--landscape"),
            "{card}: {}",
            wrapper.class_name()
        );
    }
}

#[wasm_bindgen_test]
async fn a_resolving_agenda_shows_its_back_side_image() {
    // Past its acknowledge the agenda shows its reverse, so the image is
    // the back side, named as the back side prints it.
    let row = mount_advancing(AdvanceDeck::Agenda, WHATS_GOING_ON, AdvanceStep::Finalize).await;
    common::assert_card_image(
        &image_of(&row, ".card--agenda"),
        "01105b.png",
        "A Lapse in Time",
    );
}

#[wasm_bindgen_test]
async fn an_agenda_awaiting_its_acknowledge_still_shows_its_front_image() {
    let row = mount_advancing(AdvanceDeck::Agenda, WHATS_GOING_ON, AdvanceStep::AwaitAck).await;
    common::assert_card_image(
        &image_of(&row, ".card--agenda"),
        "01105.png",
        "What's Going On?!",
    );
}

#[wasm_bindgen_test]
async fn a_resolving_act_shows_its_back_side_image() {
    let row = mount_advancing(AdvanceDeck::Act, THE_BARRIER, AdvanceStep::FireReverse).await;
    common::assert_card_image(
        &image_of(&row, ".card--act"),
        "01109b.png",
        "Breaking the Barrier",
    );
}

/// The agenda's card image prints its doom threshold, so no caption repeats
/// it: the doom on the agenda is its corner badge, and `doom N/T` lives in
/// the agenda's text fallback, read once the image fails.
#[wasm_bindgen_test]
async fn the_agendas_doom_is_a_badge_and_its_threshold_reads_in_its_fallback() {
    let row = mount_row(the_gathering_opens(2)).await;
    let agenda = common::one(&row, ".card--agenda");
    assert_eq!(common::texts_in(&agenda, ".corner-badge--doom"), ["2"]);
    assert!(
        common::absent(&agenda, ":scope > .threshold-stats"),
        "no caption beneath the image"
    );
    let threshold = common::one(&agenda, ".card-image-fallback .threshold-stats");
    assert_eq!(threshold.text_content().unwrap_or_default(), "doom 2/3");
    assert!(!common::shown(&threshold), "hidden while the image stands");

    common::fail_image(&image_of(&row, ".card--agenda")).await;
    assert!(common::shown(&threshold), "read once the image fails");
}

#[wasm_bindgen_test]
async fn an_agenda_with_no_doom_has_no_badge_and_its_fallback_reads_its_threshold() {
    let row = mount_row(the_gathering_opens(0)).await;
    let agenda = common::one(&row, ".card--agenda");
    assert!(common::absent(&agenda, ".corner-badge"));
    let threshold = common::one(&agenda, ".card-image-fallback .threshold-stats");
    assert_eq!(threshold.text_content().unwrap_or_default(), "doom 0/3");

    common::fail_image(&image_of(&row, ".card--agenda")).await;
    assert!(common::shown(&threshold), "read once the image fails");
}

/// The act's card image prints its clue requirement, so no caption repeats
/// it: the requirement lives in the act's text fallback, and reads once the
/// image fails.
#[wasm_bindgen_test]
async fn the_acts_clue_requirement_reads_in_its_fallback() {
    let row = mount_row(the_gathering_opens(0)).await;
    let act = common::one(&row, ".card--act");
    assert!(
        common::absent(&act, ":scope > .threshold-stats"),
        "no caption beneath the image"
    );
    let requirement = common::one(&act, ".card-image-fallback .threshold-stats");
    assert_eq!(
        requirement.text_content().unwrap_or_default(),
        "clues to advance: 2 per investigator (2)"
    );
    assert!(
        !common::shown(&requirement),
        "hidden while the image stands"
    );

    common::fail_image(&image_of(&row, ".card--act")).await;
    assert!(common::shown(&requirement), "read once the image fails");
}

#[wasm_bindgen_test]
async fn a_broken_image_falls_back_to_the_header_card() {
    let row = mount_row(the_gathering_opens(1)).await;
    for (card, name) in [
        (".card--agenda", "What's Going On?!"),
        (".card--act", "Trapped"),
    ] {
        common::fail_image(&image_of(&row, card)).await;
        let fallback = common::one(&row, &format!("{card} .card-image-fallback"));
        assert!(common::shown(&fallback), "{card}'s fallback shows");
        assert_eq!(common::text_of(&fallback, ".card-name"), name);
    }
    // Each threshold reads once, inside its card's fallback.
    for card in [".card--agenda", ".card--act"] {
        assert_eq!(common::count(&row, &format!("{card} .threshold-stats")), 1);
        assert!(common::shown(&common::one(
            &row,
            &format!("{card} .card-image-fallback .threshold-stats")
        )));
    }
    // A broken agenda's doom is read from its threshold, not a badge.
    let badge = common::one(&row, ".card--agenda .corner-badge--doom");
    assert!(
        !common::shown(&badge),
        "the badge stands down with the image"
    );
}

#[wasm_bindgen_test]
async fn hovering_the_agenda_shows_its_image_at_native_size() {
    let row = mount_row(the_gathering_opens(1)).await;
    let agenda = common::one(&row, ".card--agenda");
    common::hover(&agenda).await;
    let img = common::one(&agenda, ".popover .card-image--hover > img");
    common::assert_card_image(&img, "01105.png", "What's Going On?!");
    assert_eq!(
        common::texts_in(&agenda, ".popover .corner-badge--doom"),
        ["1"]
    );
}
