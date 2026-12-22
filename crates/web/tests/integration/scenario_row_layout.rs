//! The scenario row's place atop the board, measured against the shipped
//! `style.css`: the row is as tall as its tallest card, the act and agenda
//! images, and the map starts half a rem beneath it. Nothing else takes a
//! line of its own above the map: the board's ⋯ menu sits beside the row, and
//! the scenario-ending banner floats just beneath the row, over the top of
//! the map, rather than pushing the row and the map down.
//!
//! Real corpus cards throughout, so every pile shows a card image: Trapped
//! 01108 and What's Going On?! 01105 as the act and agenda, Ghoul Minion 01160
//! in the encounter deck and discard, and the Ghoul Priest 01116 in the
//! victory display.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::engine::InputRequest;
use game_core::scenario::{ResolutionId, ScenarioEnding};
use game_core::state::{GameState, GameStateBuilder};
use game_core::test_support::{self, seat};
use protocol::CampaignId;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::Element;

use crate::common::{self, BoardElement};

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

/// Mount the board on `state`, at a prompt, as its creator, so the ⋯ menu
/// shows (it offers Delete), as it does in the app, and return the board's `.game`.
async fn mount(state: GameState) -> BoardElement {
    common::inject_style();
    let prompt = test_support::awaiting_request(InputRequest::confirm("Continue"));
    let mut client = common::hello(state, prompt);
    client.campaign_id = Some(CampaignId::new("g-layout"));
    let board = common::mount_board(client, cards::TEST_REGISTRIES).await;
    assert!(
        !common::absent(&board.root, ".board-menu .more-menu-toggle"),
        "the ⋯ menu shows"
    );
    board.into_element(|root| common::one(root, ".game"))
}

/// Where the row and the map start, from the top of the board.
fn offsets(game: &Element) -> (f64, f64) {
    let top = game.get_bounding_client_rect().top();
    (
        common::rect(game, ".scenario-row").top() - top,
        common::rect(game, ".board-main").top() - top,
    )
}

#[wasm_bindgen_test]
async fn the_scenario_row_is_as_tall_as_its_cards_and_the_map_starts_just_beneath_it() {
    let game = mount(full_row()).await;
    let tallest = common::rect(&game, ".card--act > .card-image--slot > img").height();
    let row = common::rect(&game, ".scenario-row");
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
    let menu = common::rect(&game, ".board-menu .more-menu-toggle");
    assert!(
        menu.left() >= row.right(),
        "the ⋯ menu sits beside the row ({}), not over it ({})",
        row.right(),
        menu.left()
    );
    let gap = map_top - (row_top + row.height());
    assert!(
        (gap - common::rem() / 2.0).abs() <= SLACK,
        "the map starts half a rem beneath the row, not {gap}px"
    );
}

#[wasm_bindgen_test]
async fn the_resolution_banner_floats_beneath_the_row_without_moving_the_row_or_the_map() {
    let playing = mount(full_row()).await;
    let mut ended = full_row();
    // Reached, with a prompt of it still to answer.
    ended.ending = Some(ScenarioEnding::Resolution(ResolutionId::new(1)));
    let over = mount(ended).await;

    let ((row_over, map_over), (row_playing, map_playing)) = (offsets(&over), offsets(&playing));
    assert!(
        (row_over - row_playing).abs() <= SLACK && (map_over - map_playing).abs() <= SLACK,
        "the row and the map sit at {row_over} and {map_over}, not at {row_playing} and \
         {map_playing} as with no ending"
    );
    let banner = common::one(&over, ".resolution");
    assert!(common::shown(&banner));
    banner.scroll_into_view();
    let r = banner.get_bounding_client_rect();
    let row = common::one(&over, ".scenario-row");
    let row_bottom = row.get_bounding_client_rect().bottom();
    assert!(
        r.top() >= row_bottom - SLACK,
        "beneath the row, leaving the act and agenda readable: the row ends \
         at {row_bottom}px, the banner starts at {}px",
        r.top()
    );
    // It is on top where it lies: at its centre it paints above the board's
    // main area beneath the row, whose top is the map (in this short page the
    // dock squeezes the map to a sliver, so the area is what it overlaps).
    // Paint order rather than the topmost hit, since every test mounts into
    // one page and another's fixed overlay may cover them all.
    let (x, y) = (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
    let beneath = common::one(&over, ".board-main");
    #[expect(clippy::cast_possible_truncation, reason = "pixel coordinates")]
    let stack = web_sys::window()
        .and_then(|w| w.document())
        .expect("the document")
        .elements_from_point(x as f32, y as f32);
    let stack: Vec<Element> = stack
        .iter()
        .filter_map(|el| el.dyn_into::<Element>().ok())
        .collect();
    let at = |pred: &dyn Fn(&Element) -> bool| stack.iter().position(pred);
    let banner_at = at(&|el| banner.contains(Some(el.unchecked_ref())));
    let beneath_at = at(&|el| beneath.contains(Some(el.unchecked_ref())));
    assert!(beneath_at.is_some(), "the banner lies over the map");
    assert!(
        banner_at < beneath_at && banner_at.is_some(),
        "the banner paints above the map: {banner_at:?} vs {beneath_at:?}"
    );
}
