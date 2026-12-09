//! Headless tests for the skill-test panel, mounted with the board.
//!
//! The panel is up while a test is in flight. Its header names the performer,
//! the skill and the difficulty from ST.1 on, and it says how the test stands
//! in Lucky!'s `when` window. Fed a `SkillTestStarted` batch (which latches the
//! difficulty) and then a resolution batch (the chaos token and the outcome)
//! through the store, it renders the token, total-vs-difficulty and outcome
//! lines, carries the acknowledge pause's **only** Confirm, and cannot be
//! dismissed by anything else. It keeps the result through ST.7.
//!
//! It has no scrim: the dock and the board take input while it is up, and the
//! decision and card modals stack above it.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use card_dsl::dsl::SkillTestKind;
use game_core::action::{InputResponse, PlayerAction};
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget, Responder,
};
use game_core::event::{Event, FailureReason};
use game_core::state::{
    CardCode, CardInPlay, CardInstanceId, ChaosBag, ChaosToken, Continuation, DiscardIndex,
    GameState, GameStateBuilder, Investigator, InvestigatorId, LocationId, Owner as CardOwner,
    SkillKind, SkillTestId, TokenResolution,
};
use game_core::test_support::{self, location, seat};
use leptos::prelude::*;
use leptos::task;
use protocol::logged_answer::LoggedResponse;
use protocol::{AccountId, Applied, Assignment, ClientMessage, ServerMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::store;
use web_sys::{Element, HtmlElement, PointerEvent, PointerEventInit};

use crate::common::{self, BoardHandle, Harness};

const INV: InvestigatorId = InvestigatorId(1);
const ROLAND: &str = "01001";
const LUCKY: &str = "01080";
const GUTS: &str = "01089";
const ROTTING_REMAINS: &str = "01163";

/// Roland Banks, seat 1, at location 10.
fn roland() -> Investigator {
    let mut inv = test_support::test_investigator(1);
    inv.name = String::from("Roland Banks");
    inv
}

/// Roland's `skill` test `id` in flight, at his commit. Render-only.
fn testing_with(id: u32, skill: SkillKind) -> GameState {
    let mut game = GameStateBuilder::new()
        .with_investigator_at(roland(), LocationId(10))
        .with_location(location(10))
        .with_active_investigator(INV)
        .build();
    game.continuations = test_support::from_frames_unchecked([Continuation::SkillTest(
        test_support::test_skill_test(SkillTestId(id), INV, skill, SkillTestKind::Plain, 3),
    )]);
    game
}

/// Roland's Willpower test `id` in flight. Render-only.
fn testing(id: u32) -> GameState {
    testing_with(id, SkillKind::Willpower)
}

/// The game with no test in flight.
fn idle() -> GameState {
    GameStateBuilder::new()
        .with_investigator_at(roland(), LocationId(10))
        .with_location(location(10))
        .with_active_investigator(INV)
        .build()
}

/// The cosmetic acknowledge pause: an option-less, **un-anchored** `Confirm`
/// (ADR 0011). The panel's Confirm renders only while this is live, which is
/// what guarantees it always has real engine input to submit.
fn acknowledge_pause() -> EngineOutcome {
    test_support::awaiting_confirm_input("Acknowledge the skill-test result.")
}

/// Mount the board on `game` with `outcome` live, as the account holding
/// every investigator.
async fn mount(game: GameState, outcome: EngineOutcome) -> BoardHandle {
    common::mount_board(common::hello(game, outcome), &cards::TEST_REGISTRY).await
}

/// The panel this mount rendered, if any.
fn panel(board: &BoardHandle) -> Option<Element> {
    board
        .root
        .query_selector(".skill-test-panel")
        .expect("query")
}

/// The panel this mount rendered.
fn the_panel(board: &BoardHandle) -> Element {
    panel(board).expect("the skill-test panel renders")
}

/// The panel's Confirm, if it carries one.
fn confirm(board: &BoardHandle) -> Option<HtmlElement> {
    board
        .root
        .query_selector(".skill-test-panel .str-confirm")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
}

/// Fold one `Applied` batch carrying `game`, `events` and `outcome` into
/// `board`'s store, answering the prompt the store holds, so a second call
/// follows the first.
fn apply(board: &BoardHandle, game: &GameState, events: Vec<Event>, outcome: EngineOutcome) {
    board.store.update(|s| {
        let answered = s.prompt;
        store::reduce(
            s,
            ServerMessage::Applied(Applied {
                answered,
                by: INV,
                response: LoggedResponse::Confirm,
                prompt: answered.next(),
                state: Box::new(game.clone()),
                events,
                outcome,
            }),
        );
    });
}

fn started(skill: SkillKind, difficulty: i8) -> Event {
    Event::SkillTestStarted {
        investigator: INV,
        skill,
        difficulty,
    }
}

fn revealed(modifier: i8) -> Event {
    Event::ChaosTokenRevealed {
        token: ChaosToken::Numeric(modifier),
        resolution: TokenResolution::Modifier(modifier),
    }
}

fn succeeded(margin: i8) -> Event {
    Event::SkillTestSucceeded {
        investigator: INV,
        skill: SkillKind::Willpower,
        margin,
    }
}

/// Drive `board` through test `id` (difficulty 3, +1 token, succeeded by 2)
/// with `outcome` live in the final batch.
async fn resolve_a_test(board: &BoardHandle, id: u32, outcome: EngineOutcome) {
    let game = testing(id);
    apply(
        board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        test_support::awaiting_commit_input("Commit cards", &[]),
    );
    apply(board, &game, vec![revealed(1), succeeded(2)], outcome);
    task::tick().await;
}

/// From ST.1 on, before anything has resolved, every account sees which test is
/// running: its performer, its skill and its difficulty.
#[wasm_bindgen_test]
async fn from_st1_the_panel_names_the_performer_the_skill_and_the_difficulty() {
    let board = mount(idle(), EngineOutcome::Done).await;
    assert!(panel(&board).is_none(), "no test in flight, no panel");

    let game = testing_with(0, SkillKind::Combat);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Combat, 4)],
        test_support::awaiting_commit_input("Commit cards", &[]),
    );
    task::tick().await;

    let panel = the_panel(&board);
    assert_eq!(
        common::text_of(&panel, ".stp-header"),
        "Roland Banks — Combat vs 4"
    );
    assert!(
        panel
            .query_selector(".str-outcome")
            .expect("query")
            .is_none(),
        "nothing has resolved yet"
    );
}

/// Lucky! 01080: *"Fast. Play when you would fail a skill test. Get +2 to your
/// skill value for that test."* In its `when` window the panel says by how much
/// the test is failing, and the strip carrying the prompt no longer does.
#[wasm_bindgen_test]
async fn in_luckys_window_the_panel_says_how_the_test_stands_and_the_strip_does_not() {
    // Intellect 3 + 0 against 6: failing by 3, with Lucky! in hand.
    let window = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).resources(5).hand([LUCKY]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Intellect, 6)
        .commit(&[]);
    let board = mount(
        window.state().clone(),
        test_support::awaiting_request(window.prompt().clone()),
    )
    .await;

    assert_eq!(
        common::text_of(&the_panel(&board), ".stp-verdict"),
        "Failing by 3"
    );
    assert!(
        common::absent(&board.root, ".provisional-verdict"),
        "the strip no longer says how the test stands"
    );
}

#[wasm_bindgen_test]
async fn renders_token_total_and_outcome_after_resolution() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;

    let panel = the_panel(&board);
    assert_eq!(
        common::text_of(&panel, ".str-token"),
        "Chaos token: +1",
        "a numeric token shows its signed value"
    );
    let text = panel.text_content().unwrap_or_default();
    assert!(text.contains("Total 5"), "shows total: {text}");
    assert!(text.contains("difficulty 3"), "shows difficulty: {text}");
    assert!(text.contains("Succeeded by 2"), "shows outcome: {text}");
}

/// Regression for #787: a symbol token whose ST.4 effect suspends for input (The
/// Gathering's Tablet dealing damage with a soak target in play) puts the
/// reveal in an earlier batch than the outcome. The panel must still name it,
/// not show the em-dash fallback.
#[wasm_bindgen_test]
async fn names_a_token_revealed_in_an_earlier_batch() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    let game = testing(0);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    // The Tablet is revealed and its ST.4 damage suspends for the soak prompt:
    // no outcome yet.
    apply(
        &board,
        &game,
        vec![Event::ChaosTokenRevealed {
            token: ChaosToken::Tablet,
            resolution: TokenResolution::Modifier(-2),
        }],
        test_support::awaiting_confirm_input("Assign the damage."),
    );
    // The resumed test resolves. No reveal in this batch.
    apply(
        &board,
        &game,
        vec![Event::SkillTestFailed {
            investigator: INV,
            skill: SkillKind::Willpower,
            reason: FailureReason::Total,
            by: 2,
        }],
        acknowledge_pause(),
    );
    task::tick().await;

    let panel = the_panel(&board);
    let line = common::one(&panel, ".str-token");
    let token_line = line.text_content().unwrap_or_default();
    let tablet = common::one(&line, ".glyph.glyph--tablet");
    assert_eq!(
        tablet.text_content().as_deref(),
        Some("o"),
        "draws the tablet revealed two batches earlier as its glyph: {token_line}"
    );
    assert_eq!(
        tablet.get_attribute("aria-label").as_deref(),
        Some("tablet")
    );
    assert_eq!(
        common::text_of(&line, ".str-resolution"),
        "-2",
        "with its modifier"
    );
    assert!(
        !token_line.contains('—'),
        "no em-dash fallback: {token_line}"
    );
    let text = panel.text_content().unwrap_or_default();
    assert!(text.contains("Failed by 2"), "shows outcome: {text}");
}

/// A test that drew no chaos token at all shows the em dash on the token line.
#[wasm_bindgen_test]
async fn shows_the_em_dash_when_no_token_was_drawn() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    let game = testing(0);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    // The resolution, with no `ChaosTokenRevealed` before it.
    apply(&board, &game, vec![succeeded(1)], acknowledge_pause());
    task::tick().await;

    assert_eq!(
        common::text_of(&the_panel(&board), ".str-token"),
        "Chaos token: —",
        "no token drawn shows the em dash"
    );
}

#[wasm_bindgen_test]
async fn its_confirm_submits_the_acknowledge() {
    let mut board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let confirms = board
        .root
        .query_selector_all(".str-confirm, .confirm")
        .expect("query")
        .length();
    assert_eq!(confirms, 1, "the panel's Confirm is the pause's only one");

    confirm(&board)
        .expect("the panel carries the pause's Confirm")
        .click();
    task::tick().await;
    assert_eq!(submitted(&mut board), InputResponse::Confirm);
}

/// The result is public; the pause is the answering account's to advance.
#[wasm_bindgen_test]
async fn an_account_not_answering_the_pause_sees_the_result_without_a_confirm() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    board.store.update(|s| {
        s.assigned = Assignment::all_to(AccountId(2), [INV]);
    });
    task::tick().await;

    let text = the_panel(&board).text_content().unwrap_or_default();
    assert!(text.contains("Succeeded by 2"), "shows outcome: {text}");
    assert!(confirm(&board).is_none(), "but no Confirm");
}

/// After the Confirm the test goes on to ST.7, where the performer orders the
/// results: the result stays on screen, so that pick has its context, and the
/// Confirm is gone with the pause.
#[wasm_bindgen_test]
async fn after_the_confirm_the_result_is_still_shown_at_st7() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    apply(
        &board,
        &testing(0),
        vec![],
        test_support::awaiting_pick_single_with(
            "Choose the next result to apply",
            vec![
                ChoiceOption::new(OptionId(0), "Draw 1 card"),
                ChoiceOption::new(OptionId(1), "Heal 1 horror"),
            ],
        ),
    );
    task::tick().await;

    let text = the_panel(&board).text_content().unwrap_or_default();
    assert!(text.contains("Total 5"), "shows total: {text}");
    assert!(text.contains("Succeeded by 2"), "shows outcome: {text}");
    assert!(
        confirm(&board).is_none(),
        "the pause, and its Confirm, are gone"
    );
}

/// A resolved test whose pause is off (or already answered) shows its result,
/// but carries no Confirm with no pause to answer.
#[wasm_bindgen_test]
async fn no_confirm_without_a_live_acknowledge() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, EngineOutcome::Done).await;
    assert!(the_panel(&board)
        .text_content()
        .unwrap_or_default()
        .contains("Succeeded by 2"));
    assert!(confirm(&board).is_none(), "no live pause ⇒ no Confirm");
}

/// The test torn down at ST.8 takes the panel with it.
#[wasm_bindgen_test]
async fn the_panel_closes_once_the_test_ends() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    apply(
        &board,
        &idle(),
        vec![Event::SkillTestEnded { investigator: INV }],
        EngineOutcome::Done,
    );
    task::tick().await;
    assert!(panel(&board).is_none(), "no test in flight, no panel");
}

/// Dismissal submits real engine input, so nothing but the Confirm may do it:
/// a click on the panel itself submits nothing and leaves it up.
#[wasm_bindgen_test]
async fn a_click_on_the_panel_does_not_dismiss_it() {
    let mut board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    the_panel(&board)
        .dyn_into::<HtmlElement>()
        .expect("HtmlElement")
        .click();
    task::tick().await;
    assert!(
        board.rx.try_recv().is_err(),
        "a click on the panel submits nothing"
    );
    assert!(panel(&board).is_some(), "the panel is still up");
}

/// Dispatch one pointer event at `(x, y)` on `el`, as a real gesture would.
///
/// The gesture itself is synthesised, but pointer *capture* is not exercised —
/// the events are dispatched straight at the panel, and the capture call the
/// handler makes on a synthetic pointer id is allowed to fail. What is under
/// test is this module's response to the gesture, not the browser's plumbing.
fn pointer_at(el: &Element, kind: &str, x: i32, y: i32) {
    let init = PointerEventInit::new();
    init.set_bubbles(true);
    init.set_client_x(x);
    init.set_client_y(y);
    let ev =
        PointerEvent::new_with_event_init_dict(kind, &init).expect("construct a pointer event");
    el.dispatch_event(&ev).expect("dispatch");
}

/// Drag `el` from `(from_x, from_y)` to `(to_x, to_y)`.
fn drag(el: &Element, from: (i32, i32), to: (i32, i32)) {
    pointer_at(el, "pointerdown", from.0, from.1);
    pointer_at(el, "pointermove", to.0, to.1);
    pointer_at(el, "pointerup", to.0, to.1);
}

fn style_of(el: &Element) -> String {
    el.get_attribute("style").unwrap_or_default()
}

/// The panel can be dragged aside, by its inset properties and never by a
/// `transform`, which would misplace the context menus inside it. Dragging must
/// not break the way out: the Confirm still submits after the panel has moved.
#[wasm_bindgen_test]
async fn its_confirm_still_submits_after_the_panel_has_been_dragged() {
    let mut board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let panel = the_panel(&board);

    drag(&panel, (200, 200), (320, 140));
    task::tick().await;
    let style = style_of(&panel);
    assert!(
        style.contains("--drag-x: 120px") && style.contains("--drag-y: -60px"),
        "the panel stays where it was put: {style}"
    );
    assert!(
        !style.contains("transform"),
        "and moves with no transform: {style}"
    );

    confirm(&board)
        .expect("the panel carries the pause's Confirm")
        .click();
    task::tick().await;
    assert_eq!(submitted(&mut board), InputResponse::Confirm);
}

/// A press that lands on the Confirm button starts no gesture: the button is the
/// panel's only way out, and the drag surface must not swallow it.
#[wasm_bindgen_test]
async fn a_press_on_confirm_does_not_drag_the_panel() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let panel = the_panel(&board);
    let button = confirm(&board).expect("the panel carries the pause's Confirm");

    drag(&button, (200, 200), (320, 140));
    task::tick().await;
    let style = style_of(&panel);
    assert!(
        style.contains("--drag-x: 0px; --drag-y: 0px"),
        "the panel has not moved: {style}"
    );
}

/// Drag state belongs to the test: a panel parked aside stays put through the
/// test's prompts, and the next test's panel opens in its corner again.
///
/// The second test starts in the same update as the first is acknowledged, so
/// the panel never goes away in between: the case a reset keyed on liveness
/// alone would miss.
#[wasm_bindgen_test]
async fn the_next_tests_panel_opens_in_its_corner_again() {
    let board = mount(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    drag(&the_panel(&board), (200, 200), (320, 140));
    task::tick().await;
    assert!(
        style_of(&the_panel(&board)).contains("120px"),
        "moved first"
    );

    resolve_a_test(&board, 1, acknowledge_pause()).await;

    let style = style_of(&the_panel(&board));
    assert!(
        style.contains("--drag-x: 0px; --drag-y: 0px"),
        "the next test's panel is back in its corner: {style}"
    );
}

/// The panel has no scrim, and it stacks above the map's nodes and below the
/// raised band of a node whose menu or popover is open, so a location menu
/// opened under it shows above it. A decision modal opened during a test (a
/// `ChooseOne` under it) renders above the panel.
#[wasm_bindgen_test]
async fn a_decision_modal_opened_during_a_test_renders_above_the_panel() {
    common::inject_style();
    let decision = test_support::awaiting_request(
        InputRequest::pick_single(
            "Choose one",
            vec![
                ChoiceOption::new(OptionId(0), "Heal 1 damage"),
                ChoiceOption::new(OptionId(1), "Heal 1 horror"),
            ],
        )
        .deciding()
        .answered_by(Responder::Investigator(INV)),
    );
    let board = mount(testing(0), decision).await;

    let panel = z_index(&the_panel(&board));
    let modal = z_index(&common::one(&board.root, ".decision-modal"));
    assert!(
        panel < modal,
        "the decision modal ({modal}) is above the panel ({panel})"
    );
    assert!(
        panel > 1 && panel < 15,
        "above the map's nodes (1), below a node's raised menu band (20/21) \
         and the context menus' backdrop (15): {panel}"
    );
    assert!(
        common::absent(&board.root, ".str-backdrop"),
        "the panel has no scrim"
    );
}

/// A card modal opened during a test (a search under it) renders above the
/// panel.
#[wasm_bindgen_test]
async fn a_card_modal_opened_during_a_test_renders_above_the_panel() {
    common::inject_style();
    let mut game = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).at(LocationId(10)).discard([GUTS]))
        .with_location(location(10))
        .with_active_investigator(INV)
        .build();
    game.continuations = test_support::from_frames_unchecked([Continuation::SkillTest(
        test_support::test_skill_test(
            SkillTestId(0),
            INV,
            SkillKind::Willpower,
            SkillTestKind::Plain,
            3,
        ),
    )]);
    let search = test_support::awaiting_request(
        InputRequest::pick_single(
            "Choose a card to take",
            vec![
                ChoiceOption::new(OptionId(0), "Guts").at(OptionTarget::DiscardCard {
                    investigator: INV,
                    index: DiscardIndex(0),
                }),
            ],
        )
        .at(OptionTarget::DiscardPile(INV))
        .answered_by(Responder::Investigator(INV)),
    );
    let board = mount(game, search).await;

    let panel = z_index(&the_panel(&board));
    let modal = z_index(&common::one(&board.root, ".card-modal"));
    assert!(
        panel < modal,
        "the card modal ({modal}) is above the panel ({panel})"
    );
}

/// While the panel is up, a helper's hand stays theirs to commit from: the
/// commit goes through the dock and the engine takes it. Rotting Remains 01163,
/// *"Revelation - Test [willpower] (3)."*, with Guts 01089 in hand.
#[wasm_bindgen_test]
async fn a_hand_card_in_the_dock_can_be_committed_while_the_panel_is_up() {
    let mut inv = test_support::test_investigator(1);
    inv.actions_remaining = 1;
    inv.investigator_card = CardInPlay::enter_play(
        CardCode::new(ROLAND),
        CardInstanceId(u32::MAX - 1),
        CardOwner::Investigator(INV),
    );
    inv.hand = vec![CardCode::new(GUTS)];
    inv.deck = vec![CardCode::new("01020"), CardCode::new("01021")];
    let mut state = GameStateBuilder::default()
        .with_investigator(inv)
        .with_round(1)
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(1)]))
        .with_encounter_deck([ROTTING_REMAINS])
        .build();
    state.interactive_acknowledge = true;
    let seeded = test_support::TestSession::new(state, cards::TEST_REGISTRIES)
        .take(&game_core::engine::enumerate::TurnAction::Resource { investigator: INV })
        .finish();
    let mut h = Harness::mount(seeded.state, seeded.outcome).await;
    h.find(".turn-control").click();
    h.pump().await;
    h.find(".encounter-draw").click();
    h.pump().await;

    assert!(
        !h.absent(".skill-test-panel"),
        "the panel is up at the commit"
    );
    h.find(".dock .hand-slot.selectable").click();
    task::tick().await;
    h.find(".dock .prompt-strip .confirm").click();
    h.pump().await;

    let committed: Vec<_> = h
        .state()
        .current_skill_test()
        .expect("the test is at its acknowledge pause")
        .committed
        .iter()
        .map(|card| card.code.clone())
        .collect();
    assert_eq!(committed, [CardCode::new(GUTS)]);
}

/// While the panel is up, the board takes clicks: a location's option opens
/// its menu, and the menu submits.
#[wasm_bindgen_test]
async fn a_board_entity_can_be_clicked_while_the_panel_is_up() {
    let outcome = test_support::awaiting_pick_single_with(
        "Choose a location",
        vec![ChoiceOption::new(OptionId(0), "Investigate")
            .at(OptionTarget::Location(LocationId(10)))],
    );
    let mut board = mount(testing(0), outcome).await;
    assert!(panel(&board).is_some(), "the panel is up");

    common::click(&common::one(&board.root, ".map-location .menu-hit"));
    task::tick().await;
    common::click(&common::one(&board.root, ".context-menu .menu-item"));
    task::tick().await;
    assert_eq!(
        submitted(&mut board),
        InputResponse::PickSingle(OptionId(0))
    );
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

/// `el`'s computed `z-index`.
fn z_index(el: &Element) -> i32 {
    common::computed(el, "z-index")
        .parse()
        .unwrap_or_else(|_| panic!("{} is positioned", el.class_name()))
}
