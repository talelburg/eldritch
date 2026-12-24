//! Map rail markers as art crops: every occupant of a location's rail (an
//! investigator, an enemy, a card in play at the location, an attachment) is a
//! square marker whose background is a crop of its card image, named for the
//! card. A hidden probe `<img>` carries the same URL; when it fails, the marker
//! falls back to the text token. Hovering a marker shows the whole card
//! image, and an enemy's marker shows its damage and its doom as badges and its
//! exhaustion as a class.
//!
//! The image base is the tests' stub, a blank image that always loads: these
//! tests assert the probe's `src` and `alt`, and fire `error` themselves. Real corpus
//! cards, named as `core.json` prints them: the Study 01111, Roland Banks
//! 01001, Ghoul Priest 01116 (an enemy), Lita Chantler 01117 (an asset) and
//! Obscuring Fog 01168 (a treachery that attaches to a location).
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::engine::EngineOutcome;
use game_core::state::{
    CardInPlay, CardInstanceId, GameState, GameStateBuilder, LocationId, Owner as CardOwner,
};
use game_core::test_support::{enemy, location, seat};
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, BoardElement};

const STUDY: LocationId = LocationId(1);

/// The Study with every kind of occupant in its rail: Roland Banks, an
/// exhausted Ghoul Priest with 2 damage, Lita Chantler at the location and
/// Obscuring Fog attached to it.
fn crowded_study() -> GameState {
    let study = location(STUDY)
        .as_card("01111")
        .cards_at_location([CardInPlay::enter_play(
            CardCode::new("01117"),
            CardInstanceId(60),
            CardOwner::Scenario,
        )])
        .attachments([CardInPlay::enter_play(
            CardCode::new("01168"),
            CardInstanceId(61),
            CardOwner::EncounterDeck,
        )]);
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(study)
        .with_seat(seat(1).as_card("01001").at(STUDY))
        .with_enemy(enemy(100).as_card("01116").at(STUDY).damage(2).exhausted())
        .build()
}

/// The Study with only Roland Banks and the Ghoul Priest in its rail.
fn two_at_the_study() -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(STUDY).as_card("01111"))
        .with_seat(seat(1).as_card("01001").at(STUDY))
        .with_enemy(enemy(100).as_card("01116").at(STUDY))
        .build()
}

async fn mount() -> BoardElement {
    mount_on(crowded_study()).await
}

async fn mount_on(state: GameState) -> BoardElement {
    common::inject_style();
    common::mount_board(
        common::hello(state, EngineOutcome::Done),
        cards::TEST_REGISTRIES,
    )
    .await
    .into_root()
}

/// The marker inside the rail occupant `host` (`.inv-token` and so on).
fn marker(root: &Element, host: &str) -> Element {
    common::one(
        &common::study_node(root),
        &format!("{host} .card-image--marker"),
    )
}

#[wasm_bindgen_test]
async fn each_occupant_is_a_marker_cropped_from_its_card_image() {
    let root = mount().await;
    let cases = [
        (".inv-token", "01001", "Roland Banks"),
        (".enemy-token", "01116", "Ghoul Priest"),
        (".at-location-token", "01117", "Lita Chantler"),
        (".attachment-token", "01168", "Obscuring Fog"),
    ];
    for (host, code, name) in cases {
        let marker = marker(&root, host);
        let probe = common::one(&marker, "img");
        common::assert_card_image(&probe, &format!("{code}.png"), name);
        let src = probe.get_attribute("src").unwrap_or_default();
        let style = marker.get_attribute("style").unwrap_or_default();
        assert!(
            style.contains(&format!("--marker-image:url(\"{src}\")")),
            "{host}: the background is the probe's image, got {style:?}"
        );
        assert_eq!(
            marker.get_attribute("aria-label").as_deref(),
            Some(name),
            "{host}: the marker is named for its card"
        );
        let rect = marker.get_bounding_client_rect();
        assert!(
            rect.width() > 0.0 && (rect.width() - rect.height()).abs() < 0.5,
            "{host}: a square marker, got {}x{}",
            rect.width(),
            rect.height()
        );
    }
}

/// The probe is never shown: the crop is the marker's background.
#[wasm_bindgen_test]
async fn the_probe_image_is_hidden() {
    let root = mount().await;
    let probe = common::one(&marker(&root, ".enemy-token"), "img");
    assert_eq!(common::computed(&probe, "display"), "none");
}

#[wasm_bindgen_test]
async fn a_marker_whose_image_fails_is_its_text_token() {
    let root = mount().await;
    let marker = marker(&root, ".inv-token");
    common::fail_image(&common::one(&marker, "img")).await;
    let name = common::one(&marker, ".token-name");
    assert!(common::shown(&name), "the text token stands in");
    assert_eq!(name.text_content().as_deref(), Some("Roland Banks"));
    assert_eq!(
        common::computed(&marker, "background-image"),
        "none",
        "no blank crop behind the token"
    );
}

#[wasm_bindgen_test]
async fn an_enemy_marker_shows_its_damage_and_exhaustion() {
    let root = mount().await;
    let host = common::one(&common::study_node(&root), ".enemy-token");
    assert_eq!(
        common::texts_in(&host, ".corner-badge--damage"),
        ["2"],
        "its damage is a badge"
    );
    assert!(
        host.class_list().contains("rail-marker--exhausted"),
        "exhausted, got {:?}",
        host.class_name()
    );
    let transform = common::computed(&marker(&root, ".enemy-token"), "transform");
    assert_ne!(transform, "none", "an exhausted marker is turned");
}

/// The doom on an enemy is a badge as well as its damage, and reads in the text
/// token once the image fails.
#[wasm_bindgen_test]
async fn an_enemy_marker_shows_its_doom_as_a_badge_and_in_its_text() {
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(STUDY).as_card("01111"))
        .with_seat(seat(1).as_card("01001").at(STUDY))
        .with_enemy(enemy(100).as_card("01116").at(STUDY).damage(2).doom(1))
        .build();
    let root = mount_on(state).await;
    let marker = marker(&root, ".enemy-token");
    assert_eq!(common::texts_in(&marker, ".corner-badge--damage"), ["2"]);
    assert_eq!(common::texts_in(&marker, ".corner-badge--doom"), ["1"]);

    common::fail_image(&common::one(&marker, "img")).await;
    let token = common::one(&marker, ".card-image-fallback");
    assert!(common::shown(&token), "the text token stands in");
    assert_eq!(
        token.text_content().as_deref(),
        Some("Ghoul Priest health 2/5 doom 1")
    );
}

#[wasm_bindgen_test]
async fn an_enemy_marker_without_doom_shows_none() {
    let root = mount_on(two_at_the_study()).await;
    let marker = marker(&root, ".enemy-token");
    assert!(common::absent(&marker, ".corner-badge--doom"));
    let token = common::text_of(&marker, ".card-image-fallback");
    assert_eq!(token, "Ghoul Priest health 0/5");
}

#[wasm_bindgen_test]
async fn hovering_a_marker_shows_the_whole_card_image() {
    let root = mount().await;
    let study = common::study_node(&root);
    let host = common::one(&study, ".enemy-token");
    // The pointer enters the node first, then the marker inside it: the
    // marker's popover replaces the node's, never both at once.
    common::hover(&study).await;
    common::hover(&host).await;
    let popovers = study.query_selector_all(".popover").expect("query");
    assert_eq!(popovers.length(), 1, "one popover open");
    let img = common::one(&common::one(&host, ".popover"), "img");
    common::assert_card_image(&img, "01116.png", "Ghoul Priest");
    assert_eq!(common::computed(&img, "width"), "300px", "at native size");
    common::unhover(&host).await;
    common::unhover(&study).await;
}

/// Roland's stats, which his marker has no room for, are in the popover with
/// his card image, and the marker is named for them.
#[wasm_bindgen_test]
async fn an_investigators_marker_opens_their_card_image_over_their_stats() {
    let root = mount().await;
    let study = common::study_node(&root);
    let host = common::one(&study, ".inv-token");
    let stats = "0/9 hp · 0/5 san · clues 0";
    common::assert_named(&host, stats);
    assert_eq!(host.get_attribute("role").as_deref(), Some("group"));

    common::hover(&study).await;
    common::hover(&host).await;
    let popover = common::one(&study, ".popover");
    let img = common::one(&popover, "img");
    common::assert_card_image(&img, "01001.png", "Roland Banks");
    let note = common::one(&popover, ".popover-note");
    assert_eq!(note.text_content().as_deref(), Some(stats));
    assert!(
        note.get_bounding_client_rect().top() >= img.get_bounding_client_rect().bottom(),
        "under the image"
    );
    assert_ne!(
        common::computed(&note, "background-color"),
        "rgba(0, 0, 0, 0)",
        "on a ground of its own: the popover drops its frame around an image"
    );
    common::unhover(&host).await;
    common::unhover(&study).await;
}

/// The rail beside the card is a column of markers, no wider than a
/// full-size marker: the space beside the card is what the map gives up per
/// node, so a rail wider than its markers makes every location smaller for
/// nothing.
#[wasm_bindgen_test]
async fn the_rail_is_as_narrow_as_its_markers() {
    let root = mount_on(two_at_the_study()).await;
    let rail = common::rect(&common::study_node(&root), ".node-tokens");
    let square = marker(&root, ".inv-token").get_bounding_client_rect();
    assert!(
        rail.width() >= square.width() - 0.5 && rail.width() <= square.width() * 1.1,
        "the rail is {}px wide for {}px markers",
        rail.width(),
        square.width()
    );
}

/// The narrow rail still holds a broken marker's text token: the Ghoul
/// Priest's name wraps inside the rail rather than running past it into the
/// space between nodes.
#[wasm_bindgen_test]
async fn a_broken_marker_s_text_token_wraps_inside_the_rail() {
    let root = mount().await;
    let rail = common::rect(&common::study_node(&root), ".node-tokens");
    let marker = marker(&root, ".enemy-token");
    common::fail_image(&common::one(&marker, "img")).await;
    let token = common::one(&marker, ".card-image-fallback");
    assert!(common::shown(&token), "the text token stands in");
    let rect = token.get_bounding_client_rect();
    assert!(
        rect.left() >= rail.left() - 0.5 && rect.right() <= rail.right() + 0.5,
        "the token spans {}..{}px, the rail {}..{}px",
        rect.left(),
        rect.right(),
        rail.left(),
        rail.right()
    );
    assert!(
        token.scroll_width() <= token.client_width(),
        "the token's text overflows it: {}px in {}px",
        token.scroll_width(),
        token.client_width()
    );
}

/// A crowded rail shrinks its markers so the whole column stands beside the
/// card: the Study's four occupants all end above the card's bottom edge,
/// rather than the last spilling onto the node below, and stay square.
#[wasm_bindgen_test]
async fn a_crowded_rail_fits_beside_its_card() {
    let root = mount().await;
    let study = common::study_node(&root);
    let card = common::rect(&study, ":scope > .card-image");
    let markers = common::all(&study, ".node-tokens .card-image--marker");
    assert_eq!(markers.len(), 4, "four occupants");
    for marker in markers {
        let rect = marker.get_bounding_client_rect();
        let name = marker.get_attribute("aria-label").unwrap_or_default();
        assert!(
            rect.bottom() <= card.bottom() + 0.5,
            "{name}: the marker ends at {}px, below the card's {}px",
            rect.bottom(),
            card.bottom()
        );
        assert!(
            rect.width() > 0.0 && (rect.width() - rect.height()).abs() < 0.5,
            "{name}: a square marker, got {}x{}",
            rect.width(),
            rect.height()
        );
    }
}

/// Two markers fit beside the card at full size: 2.6em at the rail's 0.92em.
#[wasm_bindgen_test]
async fn two_markers_keep_their_full_size() {
    let root = mount_on(two_at_the_study()).await;
    let map_em: f64 = common::computed(&common::one(&root, ".map"), "font-size")
        .trim_end_matches("px")
        .parse()
        .expect("a px font size");
    let full = 2.6 * 0.92 * map_em;
    for host in [".inv-token", ".enemy-token"] {
        let rect = marker(&root, host).get_bounding_client_rect();
        assert!(
            (rect.width() - full).abs() < 0.5 && (rect.height() - full).abs() < 0.5,
            "{host}: {full}px square, got {}x{}",
            rect.width(),
            rect.height()
        );
    }
}
