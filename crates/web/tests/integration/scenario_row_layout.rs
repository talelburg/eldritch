//! The scenario row's place atop the board, measured against the shipped
//! `style.css`: the row is as tall as its tallest card, the act and agenda
//! images, and the map starts half a rem beneath it. Nothing else takes a
//! line of its own above the map: the board's ⋯ menu sits beside the row, and
//! the scenario-ending banner floats over the top of the board rather than
//! pushing the row and the map down.
//!
//! Real corpus cards throughout, so every pile shows a card image: Trapped
//! 01108 and What's Going On?! 01105 as the act and agenda, Ghoul Minion 01160
//! in the encounter deck and discard, and the Ghoul Priest 01116 in the
//! victory display.
#![cfg(target_arch = "wasm32")]

use game_core::engine::EngineOutcome;
use game_core::scenario::{ResolutionId, ScenarioEnding};
use game_core::state::{CardCode, GameState, GameStateBuilder};
use game_core::test_support::seat;
use protocol::GameId;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::{DomRect, Element};

use crate::common;

/// Measurements agree to within this many pixels (sub-pixel rounding).
const SLACK: f64 = 1.0;

/// Every element of the scenario row holding a card: the act, the agenda,
/// the encounter deck, and a card in each pile.
fn full_row() -> GameState {
    let mut state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card("01001"))
        .with_act_deck(["01108"])
        .with_agenda_deck(["01105"])
        .with_agenda_doom(1)
        .with_encounter_deck(["01160", "01160"])
        .with_encounter_discard(["01160"])
        .build();
    state.victory_display = vec![CardCode::new("01116")];
    state
}

/// Mount the board on `state` as its creator, so the ⋯ menu shows (it offers
/// Delete), as it does in the app, and return the board's `.game`.
async fn mount(state: GameState) -> Element {
    common::inject_style();
    let mut client = common::hello(state, EngineOutcome::Done);
    client.game_id = Some(GameId::new("g-layout"));
    let root = common::mount_board(client, &cards::TEST_REGISTRY)
        .await
        .root;
    assert!(
        !common::absent(&root, ".board-menu .more-menu-toggle"),
        "the ⋯ menu shows"
    );
    common::one(&root, ".game")
}

fn rect(within: &Element, sel: &str) -> DomRect {
    common::one(within, sel).get_bounding_client_rect()
}

/// The root font size, in pixels.
fn rem() -> f64 {
    let html = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
        .expect("the root element");
    common::computed(&html, "font-size")
        .trim_end_matches("px")
        .parse()
        .expect("a px font size")
}

/// Where the row and the map start, from the top of the board.
fn offsets(game: &Element) -> (f64, f64) {
    let top = game.get_bounding_client_rect().top();
    (
        rect(game, ".scenario-row").top() - top,
        rect(game, ".board-main").top() - top,
    )
}

#[wasm_bindgen_test]
async fn the_scenario_row_is_as_tall_as_its_cards_and_the_map_starts_just_beneath_it() {
    let game = mount(full_row()).await;
    let tallest = rect(&game, ".card--act > .card-image--slot > img").height();
    let row = rect(&game, ".scenario-row");
    assert!(
        (row.height() - tallest).abs() <= SLACK,
        "row {} vs its act card {tallest}",
        row.height()
    );
    let (row_top, map_top) = offsets(&game);
    assert!(
        row_top.abs() <= SLACK,
        "nothing takes a line above the row: it starts {row_top}px down"
    );
    let menu = rect(&game, ".board-menu .more-menu-toggle");
    assert!(
        menu.left() >= row.right(),
        "the ⋯ menu sits beside the row ({}), not over it ({})",
        row.right(),
        menu.left()
    );
    let gap = map_top - (row_top + row.height());
    assert!(
        (gap - rem() / 2.0).abs() <= SLACK,
        "the map starts half a rem beneath the row, not {gap}px"
    );
}

#[wasm_bindgen_test]
async fn the_resolution_banner_floats_over_the_board_without_moving_the_row_or_the_map() {
    let playing = mount(full_row()).await;
    let mut ended = full_row();
    ended.ending = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    let over = mount(ended).await;

    assert_eq!(
        offsets(&over),
        offsets(&playing),
        "the row and the map sit where they do with no ending"
    );
    // It is on top where it lies: the point at its centre hits the banner,
    // not the row beneath it.
    let banner = common::one(&over, ".resolution");
    assert!(common::shown(&banner));
    // Every test mounts into one page, so bring this board into the viewport,
    // where the hit test looks.
    banner.scroll_into_view();
    let r = banner.get_bounding_client_rect();
    let (x, y) = (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
    #[expect(clippy::cast_possible_truncation, reason = "pixel coordinates")]
    let hit = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.element_from_point(x as f32, y as f32))
        .expect("an element at the banner's centre");
    assert!(
        banner.contains(Some(hit.unchecked_ref())),
        "the banner is on top, not {}",
        hit.class_name()
    );
    assert!(
        r.top() >= over.get_bounding_client_rect().top() - SLACK,
        "at the top of the board"
    );
}
