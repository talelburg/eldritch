//! Headless tests for the committed cards on the skill-test panel.
//!
//! Roland Banks performs a Willpower test: Rotting Remains 01163,
//! *"Revelation - Test [willpower] (3). For each point you fail by, take 1
//! horror."* Daisy Walker, beside him, commits Fearless 01067 (*"If this skill
//! test is successful, heal 1 horror."*), and Roland commits Guts 01089 (*"Max
//! 1 committed per skill test. If this test is successful, draw 1 card."*).
//! Both add an ST.7 result, so on a success Roland orders them.
//!
//! The panel shows each committed card as a tile labelled with its committer.
//! At ST.7's result-order pick, each option anchored to a committed card
//! (`OptionTarget::CommittedCard`) opens a context menu on its tile, and the
//! prompt strip carries none of them.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use card_dsl::dsl::SkillTestKind;
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{ChoiceOption, EngineOutcome, OptionId, OptionTarget};
use game_core::state::{
    CardCode, CommittedCard, CommittedIndex, Continuation, GameState, GameStateBuilder,
    Investigator, InvestigatorId, LocationId, SkillKind, SkillTestId,
};
use game_core::test_support::{self, location};
use leptos::prelude::*;
use leptos::task;
use protocol::{AccountId, Assignment, ClientMessage};
use wasm_bindgen_test::*;
use web_sys::{Element, PointerEvent, PointerEventInit};

use crate::common::{self, BoardHandle};

const ROLAND: InvestigatorId = InvestigatorId(1);
const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const FEARLESS: &str = "01067";
const GUTS: &str = "01089";

/// Seat `seat`, named `name`, at [`HERE`].
fn investigator(seat: u32, name: &str) -> Investigator {
    let mut inv = test_support::test_investigator(seat);
    inv.name = String::from(name);
    inv
}

/// Roland's Willpower test in flight, with Daisy's Fearless and then Roland's
/// Guts committed to it. Render-only.
fn fearless_and_guts_committed() -> GameState {
    let mut game = GameStateBuilder::new()
        .with_investigator_at(investigator(1, "Roland Banks"), HERE)
        .with_investigator_at(investigator(2, "Daisy Walker"), HERE)
        .with_location(location(10))
        .with_active_investigator(ROLAND)
        .build();
    let mut test = test_support::test_skill_test(
        SkillTestId(0),
        ROLAND,
        SkillKind::Willpower,
        SkillTestKind::Plain,
        3,
    );
    test.committed = vec![
        CommittedCard::new(CardCode::new(FEARLESS), DAISY),
        CommittedCard::new(CardCode::new(GUTS), ROLAND),
    ];
    game.continuations = test_support::from_frames_unchecked([Continuation::SkillTest(test)]);
    game
}

/// ST.7's result-order pick on a success, asked of Roland: Rotting Remains'
/// own result (its Revelation is in limbo, so un-anchored), then each
/// committed card's addition, anchored to its place in the committed list.
fn result_order_pick() -> EngineOutcome {
    test_support::awaiting_pick_single_with(
        "Choose which result of the skill test to apply next.",
        vec![
            ChoiceOption::new(OptionId(0), "Result of Rotting Remains"),
            ChoiceOption::new(OptionId(1), "Result of Fearless").at(OptionTarget::CommittedCard {
                index: CommittedIndex(0),
            }),
            ChoiceOption::new(OptionId(2), "Result of Guts").at(OptionTarget::CommittedCard {
                index: CommittedIndex(1),
            }),
        ],
    )
}

/// Mount the board on `game` with `outcome` live, as the account holding
/// every investigator.
async fn mount(game: GameState, outcome: EngineOutcome) -> BoardHandle {
    common::mount_board(common::hello(game, outcome), &cards::TEST_REGISTRY).await
}

/// The committed card named `name` on the panel.
fn tile(board: &BoardHandle, name: &str) -> Element {
    common::named(
        &board.root,
        ".skill-test-panel .committed-card",
        ".tile-name",
        name,
    )
}

/// The panel's committed cards, each as its name and its committer.
fn committed(board: &BoardHandle) -> Vec<(String, String)> {
    let all = board
        .root
        .query_selector_all(".skill-test-panel .committed-card")
        .expect("query");
    (0..all.length())
        .filter_map(|i| all.item(i))
        .filter_map(|node| wasm_bindgen::JsCast::dyn_into::<Element>(node).ok())
        .map(|card| {
            (
                common::text_of(&card, ".tile-name"),
                common::text_of(&card, ".committed-by"),
            )
        })
        .collect()
}

/// The one response `board` submitted.
fn submitted(board: &mut BoardHandle) -> InputResponse {
    match board.rx.try_recv().expect("a frame after tick") {
        ClientMessage::Submit {
            action: PlayerAction::ResolveInput { response, .. },
            ..
        } => response,
        other => panic!("expected a ResolveInput, got {other:?}"),
    }
}

/// The panel shows each committed card, in the order committed, labelled with
/// whoever committed it, and with its skill icons: Fearless's one
/// `[willpower]`, Guts's two.
#[wasm_bindgen_test]
async fn the_panel_shows_each_committed_card_with_its_committer() {
    let board = mount(fearless_and_guts_committed(), EngineOutcome::Done).await;

    assert_eq!(
        committed(&board),
        [
            (String::from("Fearless"), String::from("Daisy Walker")),
            (String::from("Guts"), String::from("Roland Banks")),
        ]
    );
    let icons = |name| common::count(&tile(&board, name), ".skill-icon--willpower");
    assert_eq!((icons("Fearless"), icons("Guts")), (1, 2));
}

/// At ST.7's result-order pick, each committed card's result is picked on
/// its own tile: the tile glows, and a click opens a context menu naming the
/// result, even though it is the tile's only option (ADR 0011's board-entity
/// rule). The menu submits that option.
#[wasm_bindgen_test]
async fn at_st7_a_committed_cards_result_is_picked_from_its_tile() {
    let mut board = mount(fearless_and_guts_committed(), result_order_pick()).await;
    for name in ["Fearless", "Guts"] {
        assert!(
            tile(&board, name).class_list().contains("actionable"),
            "{name} glows"
        );
    }

    common::click(&common::one(&tile(&board, "Guts"), ".menu-hit"));
    task::tick().await;
    let menu = common::one(&board.root, ".context-menu");
    assert_eq!(
        common::texts_in(&menu, ".menu-item"),
        ["Result of Guts"],
        "the menu names the tile's own result alone"
    );
    common::click(&common::one(&menu, ".menu-item"));
    task::tick().await;
    assert_eq!(
        submitted(&mut board),
        InputResponse::PickSingle(OptionId(2))
    );
}

/// The prompt strip carries none of the committed cards' options, so each
/// option has one home. It keeps the pick's un-anchored option: Rotting
/// Remains' own result, whose card is in limbo with no board surface.
#[wasm_bindgen_test]
async fn at_st7_the_strip_carries_no_committed_cards_option() {
    let board = mount(fearless_and_guts_committed(), result_order_pick()).await;

    assert_eq!(
        common::texts_in(&board.root, ".prompt-strip .strip-option"),
        ["Result of Rotting Remains"]
    );
}

/// An account that doesn't hold the performer sees the committed cards, each
/// with its committer, but no control on them: the pick is Roland's.
#[wasm_bindgen_test]
async fn an_account_not_answering_the_pick_sees_the_committed_cards_without_controls() {
    let board = mount(fearless_and_guts_committed(), result_order_pick()).await;
    board.store.update(|s| {
        s.assigned = Assignment::all_to(AccountId(2), [ROLAND, DAISY]);
    });
    task::tick().await;

    assert_eq!(committed(&board).len(), 2, "both cards still show");
    assert!(
        common::absent(&board.root, ".committed-card.actionable"),
        "no tile glows"
    );
    assert!(
        common::absent(&board.root, ".committed-card .menu-hit"),
        "and no tile opens a menu"
    );
}

/// Dispatch one pointer event at `(x, y)` on `el`, bubbling as a real one
/// would. Pointer capture is not exercised.
fn pointer_at(el: &Element, kind: &str, x: i32, y: i32) {
    let init = PointerEventInit::new();
    init.set_bubbles(true);
    init.set_client_x(x);
    init.set_client_y(y);
    let ev =
        PointerEvent::new_with_event_init_dict(kind, &init).expect("construct a pointer event");
    el.dispatch_event(&ev).expect("dispatch");
}

/// A press on a tile with a live option opens its menu rather than starting a
/// drag of the panel: a drag captures the pointer to the panel, and the click
/// that opens the menu would then land on the panel instead of the tile.
#[wasm_bindgen_test]
async fn a_press_on_a_glowing_tile_does_not_drag_the_panel() {
    let board = mount(fearless_and_guts_committed(), result_order_pick()).await;
    let hit = common::one(&tile(&board, "Guts"), ".menu-hit");

    pointer_at(&hit, "pointerdown", 200, 200);
    pointer_at(&hit, "pointermove", 320, 140);
    pointer_at(&hit, "pointerup", 320, 140);
    task::tick().await;
    let style = common::one(&board.root, ".skill-test-panel")
        .get_attribute("style")
        .unwrap_or_default();
    assert!(
        style.contains("--drag-x: 0px; --drag-y: 0px"),
        "the panel has not moved: {style}"
    );
}
