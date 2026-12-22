//! Headless render tests for the spatial board map.
//!
//! Mount `BoardView`, feed a constructed `GameState`, assert on the rendered
//! DOM. wasm32-only.
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{ChoiceOption, EngineOutcome, OptionId, OptionTarget, Registries};
use game_core::scenario::{MapCell, ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{EnemyId, GameState, GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{self, enemy, location, seat};
use leptos::prelude::Update as _;
use leptos::task;
use protocol::ClientMessage;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

use crate::common::{self, BoardElement, BoardHandle};

/// The id of a made-up scenario whose module gives map cells and nothing else.
const CITY: &str = "_map_city";

/// The Harbour's two versions share a cell, so whichever is in play stands
/// there.
static CITY_MODULE: ScenarioModule = ScenarioModule {
    resolve_symbol: None,
    setup: |_| EngineOutcome::Done,
    resolution: |_, _| EngineOutcome::Done,
    layout: &[],
    map_cells: &[
        (HARBOUR_BY_DAY, MapCell { col: 1, row: 1 }),
        (HARBOUR_BY_NIGHT, MapCell { col: 1, row: 1 }),
        (TOWER, MapCell { col: 0, row: 0 }),
        (MARKET, MapCell { col: 1, row: 0 }),
    ],
    introduction: |_| Vec::new(),
    resolution_texts: &[],
};
const HARBOUR_BY_DAY: CardCode = CardCode::from_static("_map_harbour_day");
const HARBOUR_BY_NIGHT: CardCode = CardCode::from_static("_map_harbour_night");
const TOWER: CardCode = CardCode::from_static("_map_tower");
const MARKET: CardCode = CardCode::from_static("_map_market");

static CITY_SCENARIOS: ScenarioRegistry = ScenarioRegistry {
    module_for: |id| (id.as_str() == CITY).then_some(&CITY_MODULE),
};

/// Mount a board of the made-up city holding `locations`, each a name and its
/// code, and return each one's top left corner, measured on the page.
async fn corners_in_the_city<const N: usize>(
    locations: [(&'static str, CardCode); N],
) -> [(i32, i32); N] {
    let names = locations.each_ref().map(|(name, _)| *name);
    let mut city = GameStateBuilder::new().with_scenario_id(ScenarioId::new(CITY));
    for (id, (name, code)) in (1..).zip(locations) {
        city = city.with_location(location(id).name(name).code(code));
    }
    common::inject_style();
    let registries = Registries {
        scenarios: &CITY_SCENARIOS,
        ..test_support::TEST_REGISTRIES
    };
    let board = common::hello(city.build(), EngineOutcome::Done);
    let root = common::mount_board(board, registries).await.into_root();
    names.map(|name| {
        let node: HtmlElement = common::one(&root, &format!(".map-location[data-loc=\"{name}\"]"))
            .dyn_into()
            .expect("HtmlElement");
        assert!(node.offset_height() > 0, "{name} renders with no height");
        (node.offset_left(), node.offset_top())
    })
}

/// The scenario's module places its locations, whatever order they entered
/// play in.
#[wasm_bindgen_test]
async fn locations_stand_where_their_scenarios_module_puts_them() {
    let [harbour, tower, market] = corners_in_the_city([
        ("Harbour", HARBOUR_BY_NIGHT),
        ("Tower", TOWER),
        ("Market", MARKET),
    ])
    .await;
    assert_eq!(tower.1, market.1, "the Tower and the Market share a row");
    assert_eq!(harbour.0, market.0, "the Harbour and the Market, a column");
    assert!(tower.0 < market.0, "the Tower is left of the Market");
    assert!(market.1 < harbour.1, "the Market is above the Harbour");
}

/// Two locations naming one cell are both drawn, at places of their own.
#[wasm_bindgen_test]
async fn two_locations_naming_one_cell_are_both_visible() {
    let [day, night, tower] = corners_in_the_city([
        ("Harbour by day", HARBOUR_BY_DAY),
        ("Harbour by night", HARBOUR_BY_NIGHT),
        ("Tower", TOWER),
    ])
    .await;
    assert!(
        day != night && night != tower && day != tower,
        "two nodes share a place: {day:?}, {night:?}, {tower:?}"
    );
}

/// Mount the board on a `Hello` carrying `state`, and return its root.
async fn mount_state(state: GameState) -> BoardElement {
    common::mount_board(
        common::hello(state, EngineOutcome::Done),
        test_support::TEST_REGISTRIES,
    )
    .await
    .into_root()
}

/// The `<section class="map">` under `root`.
fn map_in(root: &Element) -> Element {
    root.query_selector(".map")
        .expect("query ok")
        .expect("a .map section")
}

/// `textContent` of the map node whose `data-loc` equals `loc_name`, in the
/// map under `root`.
fn node_text(root: &Element, loc_name: &str) -> String {
    map_in(root)
        .query_selector(&format!(".map-location[data-loc=\"{loc_name}\"]"))
        .expect("query ok")
        .and_then(|el| el.text_content())
        .unwrap_or_default()
}

/// Count of `<line class="map-line">` elements in the map under `root`.
fn line_count(root: &Element) -> u32 {
    map_in(root)
        .query_selector_all("line.map-line")
        .expect("query ok")
        .length()
}

/// The map pans inside its own box, and a store update, which re-renders the
/// whole board, leaves the pan where it was put. The re-render rebuilds
/// the box in place rather than replacing it; this pins that, since a
/// replaced box would snap the map back to its corner on every update.
#[wasm_bindgen_test]
async fn the_map_keeps_its_pan_across_a_store_update() {
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Hallway").connections([LocationId(11)]))
        .with_location(location(11).name("Attic").connections([LocationId(10)]))
        .with_investigator(test_support::test_investigator(1))
        .build();
    let handle = common::mount_board(
        common::hello(state, EngineOutcome::Done),
        test_support::TEST_REGISTRIES,
    )
    .await;
    // A box far smaller than the map, scoped to this board alone, so the map
    // overflows it whatever the page's own CSS.
    handle.root.class_list().add_1("pan-test").expect("class");
    let style = leptos::prelude::document()
        .create_element("style")
        .expect("create style");
    style.set_text_content(Some(
        ".pan-test .map-box { height: 20px; width: 20px; overflow: auto; }",
    ));
    handle.root.append_child(&style).expect("append style");
    let map_box = |root: &Element| {
        root.query_selector(".map-box")
            .expect("query ok")
            .expect("a .map-box")
    };
    let panned = map_box(&handle.root);
    panned.set_scroll_top(15);
    panned.set_scroll_left(12);
    assert_eq!(panned.scroll_top(), 15, "the map overflows its box");

    handle.store.update(|s| {
        s.game.as_mut().expect("a game").round += 1;
    });
    task::tick().await;
    let rerendered = map_box(&handle.root);
    assert_eq!(
        (rerendered.scroll_left(), rerendered.scroll_top()),
        (12, 15),
        "the pan survives the re-render"
    );
}

#[wasm_bindgen_test]
async fn connected_locations_draw_a_line() {
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Hallway").connections([LocationId(11)]))
        .with_location(location(11).name("Attic").connections([LocationId(10)]))
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    assert_eq!(
        line_count(&root),
        1,
        "a connected pair must draw exactly one line"
    );
}

#[wasm_bindgen_test]
async fn isolated_location_draws_no_line() {
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Study")) // no connections
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    assert_eq!(line_count(&root), 0, "an isolated location draws no lines");
}

#[wasm_bindgen_test]
async fn investigator_renders_inside_its_location_node() {
    let mut inv = test_support::test_investigator(1);
    inv.current_location = Some(LocationId(10));
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Study"))
        .with_investigator(inv)
        .build();
    let root = mount_state(state).await;
    assert!(
        node_text(&root, "Study").contains("Test Investigator 1"),
        "investigator token must render inside its location node; Study node = {:?}",
        node_text(&root, "Study"),
    );
}

#[wasm_bindgen_test]
async fn engaged_enemy_renders_in_detail_panel_not_in_node() {
    let mut inv = test_support::test_investigator(1);
    inv.current_location = Some(LocationId(10));
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Study"))
        .with_investigator(inv)
        .with_enemy(
            enemy(100)
                .name("Mock Ghoul")
                .engaged_with(InvestigatorId(1)),
        )
        .build();
    let root = mount_state(state).await;

    // Not in the location node (engaged enemies leave the location box)…
    assert!(
        !node_text(&root, "Study").contains("Mock Ghoul"),
        "engaged enemy must NOT render in the location node; node = {:?}",
        node_text(&root, "Study"),
    );
    // …but present in the docked investigator panel.
    let panel = root
        .query_selector(".dock")
        .expect("query ok")
        .and_then(|el| el.text_content())
        .unwrap_or_default();
    assert!(
        panel.contains("Mock Ghoul"),
        "engaged enemy must render in the detail panel; panel = {panel:?}",
    );
}

/// The `class` attribute of the shroud / clue badge in the node
/// named `loc_name`. The header prints numerals only, so what a badge
/// *is* lives in its class, not in its text.
fn badge_class(root: &Element, loc_name: &str, which: &str) -> String {
    let sel = format!(".map-location[data-loc=\"{loc_name}\"] .loc-head .badge:{which}-child");
    map_in(root)
        .query_selector(&sel)
        .expect("query")
        .and_then(|el| el.get_attribute("class"))
        .unwrap_or_default()
}

/// Text of the shroud badge (first header column) and the clue badge (last).
fn header_badges(root: &Element, loc_name: &str) -> (String, String) {
    let sel = format!(".map-location[data-loc=\"{loc_name}\"] .loc-head .badge");
    let badges = map_in(root).query_selector_all(&sel).expect("query");
    assert_eq!(badges.length(), 2, "a header carries exactly two badges");
    let text = |i| {
        badges
            .item(i)
            .and_then(|n| n.text_content())
            .unwrap_or_default()
    };
    (text(0), text(1))
}

#[wasm_bindgen_test]
async fn revealed_location_shows_shroud_and_clues_as_badges() {
    let state = GameStateBuilder::new()
        .with_location(location(31).name("Attic Revealed").shroud(2).clues(5))
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    assert_eq!(
        header_badges(&root, "Attic Revealed"),
        ("2".to_string(), "5".to_string()),
        "shroud is the left badge and clues the right",
    );
    assert!(
        badge_class(&root, "Attic Revealed", "first").contains("badge--shroud"),
        "the left badge is the shroud badge",
    );
    assert!(
        badge_class(&root, "Attic Revealed", "last").contains("badge--clues"),
        "the right badge is the clue badge",
    );
    // The words are gone from the card's face — the badges carry them as titles.
    let text = node_text(&root, "Attic Revealed");
    assert!(
        !text.contains("shroud"),
        "shroud label not deleted: {text:?}"
    );
    assert!(!text.contains("clues"), "clues label not deleted: {text:?}");
}

/// A location with no clues has no clue badge in its text header (the card
/// image's printed clue value is what says the slot exists), and the shroud
/// keeps its place.
#[wasm_bindgen_test]
async fn a_revealed_location_with_no_clues_has_no_clue_badge() {
    let state = GameStateBuilder::new()
        .with_location(location(32).name("Empty Hallway").shroud(2).clues(0))
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    let sel = ".map-location[data-loc=\"Empty Hallway\"] .loc-head .badge";
    let badges = common::texts_in(&map_in(&root), sel);
    assert_eq!(badges, ["2"], "the shroud only");
    assert!(
        badge_class(&root, "Empty Hallway", "first").contains("badge--shroud"),
        "the one badge is the shroud",
    );
}

/// An unrevealed location has NO shroud or clue value to show — the printed
/// unrevealed side is "the side with no shroud value and/or clue value"
/// (RR glossary, "Location Cards"). Both badges are `?` placeholders, never the
/// revealed side's numbers.
#[wasm_bindgen_test]
async fn unrevealed_location_shows_placeholders_not_its_values() {
    let state = GameStateBuilder::new()
        .with_location(
            location(30)
                .name("Cellar Unrevealed")
                .shroud(4)
                .clues(3)
                .unrevealed(),
        )
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    assert_eq!(
        header_badges(&root, "Cellar Unrevealed"),
        ("?".to_string(), "?".to_string()),
        "an unrevealed location shows placeholders in both slots",
    );
    for which in ["first", "last"] {
        let class = badge_class(&root, "Cellar Unrevealed", which);
        assert!(
            class.contains("badge--unknown"),
            "the {which} badge is an unknown placeholder; class = {class:?}",
        );
    }
    let text = node_text(&root, "Cellar Unrevealed");
    assert!(!text.contains('4'), "shroud value leaked: {text:?}");
    assert!(!text.contains('3'), "clue value leaked: {text:?}");
}

/// The node is styled face-down by class, not by a printed "unrevealed" word.
#[wasm_bindgen_test]
async fn unrevealed_location_is_marked_by_class() {
    let state = GameStateBuilder::new()
        .with_location(location(21).name("Parlor Unrevealed").unrevealed())
        .with_investigator(test_support::test_investigator(1))
        .build();
    let root = mount_state(state).await;
    assert!(
        node_class(&root, "Parlor Unrevealed").contains("unrevealed"),
        "unrevealed node must carry the class; class = {:?}",
        node_class(&root, "Parlor Unrevealed"),
    );
    assert!(
        !node_text(&root, "Parlor Unrevealed").contains("unrevealed"),
        "the 'unrevealed' text label is gone; text = {:?}",
        node_text(&root, "Parlor Unrevealed"),
    );
}

#[wasm_bindgen_test]
async fn unengaged_enemy_renders_inside_its_location_node() {
    let state = GameStateBuilder::new()
        .with_location(location(10).name("Study"))
        .with_investigator(test_support::test_investigator(1))
        .with_enemy(enemy(100).name("Mock Ghoul").at(LocationId(10)))
        .build();
    let root = mount_state(state).await;
    assert!(
        node_text(&root, "Study").contains("Mock Ghoul"),
        "unengaged enemy must render inside its location node; Study node = {:?}",
        node_text(&root, "Study"),
    );
    // No option is anchored to it, so its marker is inert: no glow, and no
    // hit-layer advertising a click that does nothing.
    let marker = common::one(&common::study_node(&root), ".enemy-token");
    assert!(
        !marker.class_name().contains("actionable"),
        "got {:?}",
        marker.class_name()
    );
    assert!(common::absent(&marker, ".menu-hit"));
}

/// Mount the board on a `Hello` carrying `state` + `outcome`, with the
/// submitted-frame receiver on the handle.
async fn mount_interactive(state: GameState, outcome: EngineOutcome) -> BoardHandle {
    common::mount_board(common::hello(state, outcome), test_support::TEST_REGISTRIES).await
}

/// The Study 01111, where [`study_table`] stands investigator 1.
const STUDY: LocationId = LocationId(10);

/// A one-location game — the [`STUDY`] — with investigator 1 standing on it,
/// on their turn, still to be built.
fn study_table() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_location(location(STUDY).as_card("01111"))
        .with_seat(seat(1).at(STUDY))
        .open_turn(InvestigatorId(1))
}

/// [`study_table`], built.
fn study_game() -> GameState {
    study_table().build()
}

/// The `class` attribute of the map node under `root` named `loc_name`.
fn node_class(root: &Element, loc_name: &str) -> String {
    let sel = format!(".map-location[data-loc=\"{loc_name}\"]");
    map_in(root)
        .query_selector(&sel)
        .expect("query")
        .and_then(|el| el.get_attribute("class"))
        .unwrap_or_default()
}

/// A location's popover sits above every menu, so clicking the Study for
/// "Investigate" closes the Study's popover while the menu is open. It stays
/// closed while the pointer moves about with the menu open, and comes back once
/// the menu is dismissed.
#[wasm_bindgen_test]
async fn a_locations_popover_closes_while_its_menu_is_open() {
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "Investigate").at(OptionTarget::Location(STUDY))],
    );
    let root = mount_interactive(study_game(), outcome).await.into_root();
    let node = map_in(&root)
        .query_selector(".map-location[data-loc=\"Study\"]")
        .expect("query")
        .expect("the Study node");
    let find = |sel: &str| -> HtmlElement {
        node.query_selector(sel)
            .expect("query")
            .and_then(|n| n.dyn_into::<HtmlElement>().ok())
            .unwrap_or_else(|| panic!("a {sel} in the Study node"))
    };
    common::hover(&node).await;
    assert!(common::popover_text(&node).is_some(), "hovering opens it");

    find(".menu-hit").click();
    task::tick().await;
    assert!(
        node.query_selector(".context-menu")
            .expect("query")
            .is_some(),
        "the click opens the menu"
    );
    assert_eq!(common::popover_text(&node), None, "the popover closes");
    common::hover(&node).await;
    assert_eq!(
        common::popover_text(&node),
        None,
        "and stays closed while the menu is open"
    );

    find(".menu-backdrop").click();
    task::tick().await;
    common::hover(&node).await;
    assert!(
        common::popover_text(&node).is_some(),
        "with the menu dismissed, hovering opens it again"
    );
}

#[wasm_bindgen_test]
async fn actionable_location_glows_opens_menu_and_submits() {
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "Investigate").at(OptionTarget::Location(STUDY))],
    );
    let mut board = mount_interactive(study_game(), outcome).await;
    let root = board.root.clone();

    assert!(
        node_class(&root, "Study").contains("actionable"),
        "node has the actionable class"
    );

    // Clicking the node's hit-layer opens its menu (events bubble up, so the
    // hit-layer — not the node — carries the open handler).
    let map = map_in(&root);
    map.query_selector(".map-location[data-loc=\"Study\"] .menu-hit")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("a .menu-hit layer")
        .click();
    task::tick().await;

    let item = map
        .query_selector(".context-menu .menu-item")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
        .expect("a menu item rendered");
    assert_eq!(item.text_content().unwrap_or_default(), "Investigate");

    // Clicking the item submits the anchored option.
    item.click();
    task::tick().await;
    let msg = board.rx.try_recv().expect("a frame was sent after tick");
    match msg {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => assert_eq!(response, InputResponse::PickSingle(OptionId(0))),
        other => panic!("expected ResolveInput, got {other:?}"),
    }
}

/// The Study game with a Ghoul Minion 01160, id 100, exhausted and unengaged
/// at the Study, where investigator 1 stands: what an evaded Ghoul leaves on
/// the map.
fn study_game_with_an_evaded_ghoul() -> GameState {
    study_table()
        .with_enemy(enemy(100).as_card("01160").at(STUDY).exhausted())
        .build()
}

/// An evaded Ghoul sits unengaged on the map's rail, and the engine offers
/// Fight and Engage anchored to it (`enumerate.rs`: *"a co-located unengaged
/// enemy is both a Fight and an Engage target"*). Its marker is the only
/// surface that draws it, so the marker carries the menu, and its node lifts
/// so the menu isn't overpainted by the nodes drawn after it.
#[wasm_bindgen_test]
async fn an_unengaged_enemys_marker_opens_its_menu_and_submits() {
    let ghoul = OptionTarget::Enemy(EnemyId(100));
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![
            ChoiceOption::new(OptionId(0), "Fight Ghoul Minion").at(ghoul.clone()),
            ChoiceOption::new(OptionId(1), "Engage Ghoul Minion").at(ghoul),
        ],
    );
    let mut board = common::mount_game(study_game_with_an_evaded_ghoul(), outcome).await;
    let root = board.root.clone();
    let study = common::study_node(&root);
    let marker = common::one(&study, ".enemy-token");
    assert!(
        marker.class_name().contains("actionable"),
        "the Ghoul's marker is actionable, got {:?}",
        marker.class_name(),
    );
    assert!(
        node_class(&root, "Study")
            .split_whitespace()
            .any(|c| c == "has-menu"),
        "the node holding the marker lifts, got {:?}",
        node_class(&root, "Study"),
    );

    common::one(&marker, ".menu-hit")
        .dyn_into::<HtmlElement>()
        .expect("HtmlElement")
        .click();
    task::tick().await;
    let items: Vec<HtmlElement> = common::all(&map_in(&root), ".context-menu .menu-item")
        .into_iter()
        .map(|n| n.dyn_into::<HtmlElement>().expect("HtmlElement"))
        .collect();
    let labels: Vec<String> = items
        .iter()
        .map(|i| i.text_content().unwrap_or_default())
        .collect();
    assert_eq!(labels, ["Fight Ghoul Minion", "Engage Ghoul Minion"]);

    items[1].click();
    task::tick().await;
    assert_eq!(
        common::submitted(&mut board),
        InputResponse::PickSingle(OptionId(1))
    );
}

#[wasm_bindgen_test]
async fn location_without_a_matching_option_is_not_actionable() {
    // The only option anchors to a DIFFERENT location — the Study node stays inert.
    let outcome = test_support::awaiting_pick_single_with(
        "Choose an action",
        vec![ChoiceOption::new(OptionId(0), "Investigate")
            .at(OptionTarget::Location(LocationId(11)))],
    );
    let root = mount_interactive(study_game(), outcome).await.into_root();
    assert!(!node_class(&root, "Study").contains("actionable"));
}

#[wasm_bindgen_test]
async fn investigator_card_glows_for_a_reaction_anchored_to_it() {
    // A reaction on the investigator card (Roland-style) anchors to that card's
    // instance; the panel renders it as an InPlayCardView, so it glows.
    let game = GameStateBuilder::new()
        .with_investigator(test_support::test_investigator(1))
        .build();
    let iid = game
        .investigators
        .get(&InvestigatorId(1))
        .expect("investigator")
        .investigator_card
        .instance_id;
    let outcome = test_support::awaiting_pick_single_with(
        "You may trigger",
        vec![ChoiceOption::new(OptionId(0), "Trigger").at(OptionTarget::CardInstance(iid))],
    );
    let root = mount_interactive(game, outcome).await.into_root();
    let slot = root
        .query_selector(".investigator-card .card-slot")
        .expect("query")
        .expect("an investigator-card .card-slot");
    assert!(
        slot.class_name().contains("actionable"),
        "investigator card glows for a reaction anchored to it"
    );
}
