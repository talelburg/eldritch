//! The drawn encounter card, mounted as the account that answers for the drawer
//! and as one that doesn't.
//!
//! The prompt is the engine's own, reached by clicking Draw over the real
//! corpus, and the Resolve click goes back through the in-process server. The
//! card that surges and the one with peril are probes layered over that corpus,
//! [`SURGE_PROBE`] and [`PERIL_PROBE`].
#![cfg(target_arch = "wasm32")]

use std::sync::LazyLock;

use card_dsl::card_data::CardKind;
use game_core::card_registry::CardRegistry;
use game_core::engine::{OptionTarget, Registries};
use game_core::test_support::{self, MockRegistry};
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, BoardHandle, Harness};

/// Probe: a treachery that surges and does nothing else.
const SURGE_PROBE: &str = "_dc_surge_probe";

/// Probe: a treachery with peril that does nothing else.
const PERIL_PROBE: &str = "_dc_peril_probe";

/// `cards::TEST_REGISTRIES` with the two probes layered over its cards.
fn probe_registries() -> Registries {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        MockRegistry::new()
            .with_card(test_support::test_treachery_card(
                SURGE_PROBE,
                "Surge Probe",
                "Surge. (Probe; not a printed card.)",
                true,
            ))
            .with_card(test_support::test_card_metadata(
                PERIL_PROBE,
                "Peril Probe",
                CardKind::Treachery {
                    surge: false,
                    peril: true,
                    quantity: 1,
                },
            ))
            .over(&cards::TEST_REGISTRY)
    });
    Registries {
        cards: *CARDS,
        ..cards::TEST_REGISTRIES
    }
}

/// The board a `Hello` leaves while Ancient Evils 01166, which
/// [`SURGE_PROBE`]'s surge drew, waits for Roland: what a client that
/// reconnects during the pause shows.
async fn reconnected_at_the_surge_draw() -> BoardHandle {
    common::inject_style();
    let registries = probe_registries();
    let session = common::roland_about_to_draw_from(&[SURGE_PROBE, "01166"], registries)
        .confirm()
        .pick(OptionTarget::DrawnEncounterCard);
    let outcome = test_support::awaiting_request(session.prompt().clone());
    common::mount_board(common::hello(session.state().clone(), outcome), registries).await
}

/// The drawn card under `root` shows [`SURGE_PROBE`], dimmed, then the "Surge"
/// arrow, then Ancient Evils at full strength, from left to right.
#[track_caller]
fn assert_shows_the_surged_pair(root: &Element) {
    assert_eq!(
        common::image_alts(root, ".drawn-card .card-image > img"),
        ["Surge Probe", "Ancient Evils"]
    );
    assert_eq!(
        common::texts_in(root, ".drawn-card-surge > span"),
        ["Surge", "→"]
    );
    let opacity = |sel| -> f64 {
        common::computed(&common::one(root, sel), "opacity")
            .parse()
            .expect("a number")
    };
    assert!(opacity(".drawn-card-surged-from") < 1.0, "dimmed");
    assert!((opacity(".drawn-card-current") - 1.0).abs() < f64::EPSILON);
    assert_in_order_within_the_box(root, "the page");
}

/// The card that surged, the arrow and the card it drew stand from left to
/// right without overlapping, inside the drawn card's box.
#[track_caller]
fn assert_in_order_within_the_box(root: &Element, at: &str) {
    let rect = |sel| common::rect(root, sel);
    let frame = rect(".drawn-card");
    let surged_from = rect(".drawn-card-surged-from .card-image");
    let arrow = rect(".drawn-card-surge");
    let current = rect(".drawn-card-current .card-image");
    let edges = [
        frame.left(),
        surged_from.left(),
        surged_from.right(),
        arrow.left(),
        arrow.right(),
        current.left(),
        current.right(),
        frame.right(),
    ];
    assert!(edges.is_sorted(), "{at}: {edges:?}");
}

/// Ancient Evils 01166: *"**Revelation** - Place 1 doom on the current agenda.
/// This effect can cause the current agenda to advance."* The player draws it
/// and sees it before the doom lands, and Resolve places it.
#[wasm_bindgen_test]
async fn the_drawer_sees_ancient_evils_and_resolves_it() {
    common::inject_style();
    let session = common::roland_about_to_draw();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let mut h = Harness::mount(session.state().clone(), outcome).await;
    assert!(h.absent(".drawn-card"));

    h.find(".encounter-draw").click();
    h.pump().await;

    assert_eq!(
        common::text_of(&h.board.root, ".drawn-card .drawn-card-header"),
        "Roland Banks drew"
    );
    let img = common::one(&h.board.root, ".drawn-card .card-image > img");
    common::assert_card_image(&img, "01166.png", "Ancient Evils");
    assert!(
        h.absent(".prompt-strip"),
        "the modal is the prompt's sole surface"
    );
    assert_eq!(h.state().agenda_doom(), 0);

    h.find(".drawn-card-resolve").click();
    h.pump().await;

    assert!(h.absent(".drawn-card"), "resolving takes the card away");
    assert_eq!(h.state().agenda_doom(), 1);
}

/// `glossary/Surge.md`: *"After drawing and resolving an encounter with the
/// surge keyword, an investigator must draw another card from the encounter
/// deck."* The card that surged is alone until it is resolved, and then stands
/// beside the card it drew, whose Resolve is the only button.
#[wasm_bindgen_test]
async fn resolving_a_card_that_surges_shows_it_beside_the_card_it_drew() {
    common::inject_style();
    let registries = probe_registries();
    let session = common::roland_about_to_draw_from(&[SURGE_PROBE, "01166"], registries);
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let mut h = Harness::mount_with(session.state().clone(), outcome, registries).await;
    h.find(".encounter-draw").click();
    h.pump().await;
    assert_eq!(
        common::image_alts(&h.board.root, ".drawn-card .card-image > img"),
        ["Surge Probe"]
    );
    assert!(h.absent(".drawn-card-surge"), "no surge drew this card");

    h.find(".drawn-card-resolve").click();
    h.pump().await;

    assert_shows_the_surged_pair(&h.board.root);
    assert_eq!(common::count(&h.board.root, ".drawn-card button"), 1);
    assert_eq!(h.state().agenda_doom(), 0);

    h.find(".drawn-card-resolve").click();
    h.pump().await;

    assert!(h.absent(".drawn-card"), "resolving takes the pair away");
    assert_eq!(h.state().agenda_doom(), 1);
}

/// Whichever account is looking, a card with peril says its drawer resolves it
/// alone. A card without peril says no such thing.
#[wasm_bindgen_test]
async fn a_card_with_peril_says_its_drawer_resolves_it_alone() {
    common::inject_style();
    let registries = probe_registries();
    let session = common::roland_about_to_draw_from(&[PERIL_PROBE], registries).confirm();
    let outcome = test_support::awaiting_request(session.prompt().clone());
    let board =
        common::mount_board(common::hello(session.state().clone(), outcome), registries).await;
    let line = "Peril: Roland Banks resolves this alone.";
    assert_eq!(common::text_of(&board.root, ".drawn-card-peril"), line);

    common::another_account_answers(&board).await;
    assert_eq!(common::text_of(&board.root, ".drawn-card-peril"), line);

    let surge_draw = reconnected_at_the_surge_draw().await;
    assert!(common::absent(&surge_draw.root, ".drawn-card-peril"));
}

/// The pair comes from the state a `Hello` carries. An account that doesn't
/// answer for Roland sees it with no button, and with no scrim over its board.
#[wasm_bindgen_test]
async fn a_client_that_reconnects_sees_the_pair_whether_or_not_it_answers() {
    let board = reconnected_at_the_surge_draw().await;
    assert_shows_the_surged_pair(&board.root);
    assert_eq!(common::count(&board.root, ".drawn-card-resolve"), 1);

    common::another_account_answers(&board).await;

    assert_shows_the_surged_pair(&board.root);
    assert!(common::absent(&board.root, ".drawn-card button"));
    assert!(common::absent(&board.root, ".drawn-card-backdrop"));
}

/// The size a drawn card has alone, in pixels.
const ALONE: f64 = 300.0;

/// On a laptop each card of the pair is as wide as a drawn card alone. On a
/// phone the two shrink alike, and the box stays on the screen, whether a card
/// shows its image or the text that stands in for a failed one.
#[wasm_bindgen_test]
async fn the_pair_shrinks_to_fit_a_narrow_screen() {
    let board = reconnected_at_the_surge_draw().await;
    let widths = |page: &Element| {
        [".drawn-card-surged-from img", ".drawn-card-current img"]
            .map(|sel| common::rect(page, sel).width())
    };

    common::in_a_window(&board, (1280, 720), |page| {
        assert_in_order_within_the_box(page, "a laptop");
        for width in widths(page) {
            assert!((width - ALONE).abs() < 1.0, "a laptop: {width}");
        }
    })
    .await;
    common::in_a_window(&board, (375, 667), |page| {
        assert_on_a_phone(page);
        let [surged_from, current] = widths(page);
        assert!(
            (surged_from - current).abs() < 1.0,
            "{surged_from}, {current}"
        );
        assert!(current > 80.0 && current < ALONE, "{current}");
    })
    .await;

    for img in common::all(&board.root, ".drawn-card .card-image > img") {
        common::fail_image(&img).await;
    }
    common::in_a_window(&board, (375, 667), assert_on_a_phone).await;
}

/// The pair and its box are on a screen 375 pixels wide, in order.
#[track_caller]
fn assert_on_a_phone(page: &Element) {
    assert_in_order_within_the_box(page, "a phone");
    let frame = common::rect(page, ".drawn-card");
    assert!(
        frame.left() >= 0.0 && frame.right() <= 375.0,
        "from {} to {}",
        frame.left(),
        frame.right()
    );
}
