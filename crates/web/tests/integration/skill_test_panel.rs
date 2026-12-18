//! Headless tests for the skill-test panel, mounted with the board.
//!
//! The panel is up while a test is in flight. Its header names the performer and
//! the skill, with the total against the difficulty, from ST.1 on, and previews
//! the cards selected at a commit prompt. It says how the test stands in
//! Lucky!'s `when` window. Fed a `SkillTestStarted` batch and then a resolution
//! batch (the chaos token and the outcome) through the store, it renders the
//! token, total-vs-difficulty and outcome lines, carries the acknowledge
//! pause's **only** Confirm, and cannot be dismissed by anything else. It keeps
//! the result through ST.7. Its total and its difficulty hover to what they
//! are made of.
//!
//! It has no scrim: the dock and the board take input while it is up, and the
//! decision and card modals stack above it.
//!
//! wasm32-only (browser DOM).
#![cfg(target_arch = "wasm32")]

use card_dsl::card_data::CardCode;
use card_dsl::dsl::SkillTestKind;
use game_core::action::InputResponse;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{
    ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget, Responder,
};
use game_core::event::{Event, FailureReason, SuccessReason};
use game_core::state::{
    ChaosBag, ChaosToken, Continuation, DiscardIndex, GameState, GameStateBuilder, InvestigatorId,
    LocationId, SkillKind, SkillTestId, TokenResolution,
};
use game_core::test_support::{self, location, seat};
use leptos::task;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

use crate::common::skill_test::{acknowledge_pause, apply, deciding, revealing, started};
use crate::common::{self, BoardHandle, Harness};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const ROLAND: &str = "01001";
const MAGNIFYING_GLASS: &str = "01030";
const LUCKY: &str = "01080";
const PERCEPTION: CardCode = CardCode::from_static("01090");
const GUTS: &str = "01089";
const ROTTING_REMAINS: &str = "01163";

/// Roland Banks, seat 1, on his turn at `HERE`.
fn rolands_turn() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).at(HERE))
        .with_location(location(HERE))
        .open_turn(INV)
}

/// `game` with Roland's `skill` test `id` in flight above its frames, at his
/// commit. Render-only.
fn with_test(mut game: GameState, id: u32, skill: SkillKind) -> GameState {
    let test = test_support::test_skill_test(SkillTestId(id), INV, skill, SkillTestKind::Plain, 3);
    game.continuations = test_support::from_frames_unchecked(
        game.continuations
            .iter()
            .cloned()
            .chain([Continuation::SkillTest(test)]),
    );
    game
}

/// Roland's `skill` test `id` in flight on his turn, at his commit.
/// Render-only.
fn testing_with(id: u32, skill: SkillKind) -> GameState {
    with_test(idle(), id, skill)
}

/// Roland's Willpower test `id` in flight. Render-only.
fn testing(id: u32) -> GameState {
    testing_with(id, SkillKind::Willpower)
}

/// Roland's turn, with no test in flight.
fn idle() -> GameState {
    rolands_turn().build()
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
        .query_selector(".skill-test-panel .stp-confirm")
        .expect("query")
        .and_then(|n| n.dyn_into::<HtmlElement>().ok())
}

fn revealed(modifier: i8) -> Event {
    Event::ChaosTokenRevealed {
        token: ChaosToken::Numeric(modifier),
        resolution: TokenResolution::Modifier(modifier),
    }
}

/// A willpower test against 3, succeeding by `margin`.
fn succeeded(margin: i8) -> Event {
    Event::SkillTestSucceeded {
        investigator: INV,
        skill: SkillKind::Willpower,
        reason: SuccessReason::Total,
        total: 3 + margin,
        difficulty: 3,
        margin,
    }
}

/// Roland's Willpower test `id` past its result: a +1 token, succeeded by 2.
/// Render-only.
fn decided(id: u32) -> GameState {
    deciding(
        revealing(
            testing(id),
            ChaosToken::Numeric(1),
            TokenResolution::Modifier(1),
        ),
        test_support::resolved_test(5, 3),
    )
}

/// Drive `board` through test `id` (difficulty 3, +1 token, succeeded by 2)
/// with `outcome` live in the final batch.
async fn resolve_a_test(board: &BoardHandle, id: u32, outcome: EngineOutcome) {
    apply(
        board,
        &testing(id),
        vec![started(SkillKind::Willpower, 3)],
        test_support::awaiting_commit_input("Commit cards", &[]),
    );
    apply(
        board,
        &decided(id),
        vec![revealed(1), succeeded(2)],
        outcome,
    );
    task::tick().await;
}

/// From ST.1 on, before anything has resolved, every account sees which test is
/// running: its performer, its skill, and the performer's total against the
/// difficulty.
#[wasm_bindgen_test]
async fn from_st1_the_panel_names_the_performer_the_skill_the_total_and_the_difficulty() {
    let board = common::mount_game(idle(), EngineOutcome::Done).await;
    assert!(panel(&board).is_none(), "no test in flight, no panel");

    let game = testing_with(0, SkillKind::Combat);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Combat, 3)],
        test_support::awaiting_commit_input("Commit cards", &[]),
    );
    task::tick().await;

    let panel = the_panel(&board);
    assert_eq!(
        common::text_of(&panel, ".stp-header"),
        "Roland Banks — h 4 vs 3"
    );
    assert!(
        panel
            .query_selector(".stp-outcome")
            .expect("query")
            .is_none(),
        "nothing has resolved yet"
    );
}

/// The header and the collapsed pill each show the tested skill as the coloured
/// icon the card tiles show, named in its title and its label, and print no
/// skill name. Roland's printed skills are 3, 3, 4 and 2.
#[wasm_bindgen_test]
async fn the_header_and_the_pill_show_each_skill_as_its_icon() {
    for (skill, name, letter, value) in [
        (SkillKind::Willpower, "willpower", "f", 3),
        (SkillKind::Intellect, "intellect", "g", 3),
        (SkillKind::Combat, "combat", "h", 4),
        (SkillKind::Agility, "agility", "i", 2),
    ] {
        let board = common::mount_game(testing_with(0, skill), EngineOutcome::Done).await;
        let header = common::one(&board.root, ".stp-header");
        common::assert_shows_skill_icon(&header, name, letter);
        assert_eq!(
            header.text_content().unwrap_or_default(),
            format!("Roland Banks — {letter} {value} vs 3")
        );

        common::click(&common::one(&board.root, ".stp-collapse"));
        task::tick().await;
        let pill = common::one(&board.root, ".stp-pill");
        common::assert_shows_skill_icon(&pill, name, letter);
        assert_eq!(
            pill.text_content().unwrap_or_default(),
            format!("{letter} {value} vs 3 · ST.2 · 0 committed")
        );
    }
}

/// A hand card selected at the commit prompt previews what it would make the
/// total, and deselecting it takes the arrow away: Guts 01089, two
/// `[willpower]`, on Roland's willpower 3.
#[wasm_bindgen_test]
async fn selecting_a_hand_card_at_the_commit_previews_its_icons_in_the_header() {
    let game = with_test(
        GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_seat(seat(1).as_card(ROLAND).at(HERE).hand([GUTS]))
            .with_location(location(HERE))
            .open_turn(INV)
            .build(),
        0,
        SkillKind::Willpower,
    );
    let board = common::mount_game(game, test_support::awaiting_commit_input("Commit", &[0])).await;
    let header = || common::text_of(&the_panel(&board), ".stp-header");
    let guts = common::one(&board.root, ".dock .hand-slot.selectable");
    assert_eq!(header(), "Roland Banks — f 3 vs 3");

    common::click(&guts);
    task::tick().await;
    assert_eq!(header(), "Roland Banks — f 3 → 5 vs 3");

    common::click(&guts);
    task::tick().await;
    assert_eq!(header(), "Roland Banks — f 3 vs 3");
}

/// What [`common::open_composition`] reads off a popover headed `heading` with
/// `rows`.
fn composition(heading: &str, rows: &[(&str, &str)]) -> (String, Vec<(String, String)>) {
    let rows = rows
        .iter()
        .map(|&(label, amount)| (label.to_owned(), amount.to_owned()))
        .collect();
    (heading.to_owned(), rows)
}

/// Hover the total and then the difficulty under `line`, which `board` shows:
/// each opens its own popover, reading `total` and `difficulty`, and leaving it
/// closes it again.
async fn assert_each_number_hovers(
    board: &BoardHandle,
    line: &str,
    total: &(String, Vec<(String, String)>),
    difficulty: &(String, Vec<(String, String)>),
) {
    for (number, expected) in [("total", total), ("difficulty", difficulty)] {
        let number = common::one(&board.root, &format!("{line} .stp-number--{number}"));
        common::hover(&number).await;
        assert_eq!(&common::open_composition(&board.root), expected, "{line}");
        assert!(
            common::absent(&board.root, &format!("{line} .popover")),
            "{line}: beside the line, so no part of its text"
        );
        common::unhover(&number).await;
        assert!(common::absent(&board.root, ".popover"), "{line}: closed");
    }
}

/// Roland investigates a shroud-2 location with Magnifying Glass 01030, *"You
/// get +1 \[intellect\] while investigating."* He commits Perception 01090, two
/// `[intellect]`, and draws the -1: 5 vs 2. The total and the difficulty each
/// say what they are made of, in the header, in the pill and in the result.
#[wasm_bindgen_test]
async fn the_total_and_the_difficulty_hover_to_what_they_are_made_of() {
    let at_commit = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(ROLAND)
                .at(HERE)
                .hand([PERCEPTION])
                .in_play([MAGNIFYING_GLASS]),
        )
        .with_location(location(HERE).shroud(2).clues(1))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(-1)]))
        .open_turn(INV)
        .session()
        .edit_state(|state| state.interactive_acknowledge = true)
        .take(&TurnAction::Investigate { investigator: INV });
    let board = common::mount_game(at_commit.state().clone(), EngineOutcome::Done).await;
    let difficulty = composition("Difficulty 2", &[("Printed shroud", "2")]);

    let total = composition(
        "Intellect 4",
        &[("Printed", "3"), ("Magnifying Glass", "+1")],
    );
    assert_each_number_hovers(&board, ".stp-header", &total, &difficulty).await;
    common::click(&common::one(&board.root, ".stp-collapse"));
    task::tick().await;
    assert_each_number_hovers(&board, ".stp-pill", &total, &difficulty).await;
    common::click(&common::one(&board.root, ".stp-pill"));
    task::tick().await;

    let decided = at_commit.commit(&[PERCEPTION]);
    apply(
        &board,
        decided.state(),
        decided.events().to_vec(),
        acknowledge_pause(),
    );
    task::tick().await;
    let total = composition(
        "Intellect 5",
        &[
            ("Printed", "3"),
            ("Magnifying Glass", "+1"),
            ("Chaos token", "-1"),
            ("Perception", "+2"),
        ],
    );
    assert_each_number_hovers(&board, ".stp-header", &total, &difficulty).await;
    assert_each_number_hovers(&board, ".stp-total", &total, &difficulty).await;
}

/// Roland commits Perception 01090, two `[intellect]`, and draws the
/// `[auto_fail]`: the total is 0 whatever he has, so its popover gives the
/// token's glyph and the automatic failure first, over his own rows, dimmed.
#[wasm_bindgen_test]
async fn an_automatic_failure_heads_the_totals_popover_over_dimmed_rows() {
    common::inject_style();
    let decided = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).at(HERE).hand([PERCEPTION]))
        .with_location(location(HERE))
        .with_chaos_bag(ChaosBag::new([ChaosToken::AutoFail]))
        .open_turn(INV)
        .session()
        .edit_state(|state| state.interactive_acknowledge = true)
        .test_skill(INV, SkillKind::Intellect, 3)
        .commit(&[PERCEPTION]);
    let board = common::mount_game(idle(), EngineOutcome::Done).await;
    let events = decided.events().to_vec();
    apply(&board, decided.state(), events, acknowledge_pause());
    task::tick().await;
    common::hover(&common::one(&board.root, ".stp-total .stp-number--total")).await;

    // `q` is the auto-fail's letter in the icon font.
    assert_eq!(
        common::open_composition(&board.root),
        composition(
            "Intellect 0",
            &[
                ("q", "Automatic failure"),
                ("Printed", "3"),
                ("Perception", "+2")
            ]
        )
    );
    let rows = common::all(&board.root, ".popover .composition-row");
    let glyph = common::one(&rows[0], ".composition-label .glyph--auto_fail");
    assert_eq!(
        glyph.get_attribute("aria-label").as_deref(),
        Some("auto-fail")
    );
    let dimmed: Vec<bool> = rows
        .iter()
        .map(|row| {
            let opacity: f64 = common::computed(row, "opacity").parse().expect("a number");
            opacity < 1.0
        })
        .collect();
    assert_eq!(dimmed, [false, true, true]);
}

/// The pointer rests on the total while Guts 01089, two `[willpower]`, is
/// selected and deselected: the open popover keeps up with the number, and sets
/// the selection apart.
#[wasm_bindgen_test]
async fn an_open_popover_stays_open_and_updates_when_its_number_changes() {
    let game = with_test(
        GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_seat(seat(1).as_card(ROLAND).at(HERE).hand([GUTS]))
            .with_location(location(HERE))
            .open_turn(INV)
            .build(),
        0,
        SkillKind::Willpower,
    );
    let board = common::mount_game(game, test_support::awaiting_commit_input("Commit", &[0])).await;
    let guts = common::one(&board.root, ".dock .hand-slot.selectable");
    let unselected = composition("Willpower 3", &[("Printed", "3")]);
    common::hover(&common::one(&board.root, ".stp-header .stp-number--total")).await;
    assert_eq!(common::open_composition(&board.root), unselected);
    assert!(common::absent(&board.root, ".composition-preview"));

    common::click(&guts);
    task::tick().await;
    assert_eq!(
        common::open_composition(&board.root),
        composition("Willpower 3 → 5", &[("Printed", "3"), ("Guts", "+2")])
    );
    assert_eq!(
        common::text_of(&board.root, ".composition-preview"),
        "If you commit:"
    );

    common::click(&guts);
    task::tick().await;
    assert_eq!(common::open_composition(&board.root), unselected);
}

/// The pointer rests on the result's total as the Confirm goes away with its
/// pause: the result part stays, and so does the popover.
#[wasm_bindgen_test]
async fn the_results_popover_outlives_the_confirm() {
    let decided = rolands_turn()
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .edit_state(|state| state.interactive_acknowledge = true)
        .test_skill(INV, SkillKind::Willpower, 3)
        .commit(&[]);
    let board = common::mount_game(idle(), EngineOutcome::Done).await;
    let events = decided.events().to_vec();
    apply(&board, decided.state(), events, acknowledge_pause());
    task::tick().await;
    common::hover(&common::one(&board.root, ".stp-total .stp-number--total")).await;
    let explained = composition("Willpower 3", &[("Printed", "3"), ("Chaos token", "+0")]);
    assert_eq!(common::open_composition(&board.root), explained);

    apply(&board, decided.state(), vec![], EngineOutcome::Done);
    task::tick().await;
    assert!(confirm(&board).is_none(), "the pause is over");
    assert_eq!(common::open_composition(&board.root), explained);
}

/// A number that goes away under the pointer takes its popover with it, and the
/// browser sends no `mouseleave` for it: the popover isn't there when the number
/// comes back.
#[wasm_bindgen_test]
async fn a_popover_closes_with_its_number_and_does_not_come_back_with_it() {
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    common::hover(&common::one(&board.root, ".stp-header .stp-number--total")).await;
    assert_eq!(common::count(&board.root, ".popover"), 1);

    common::click(&common::one(&board.root, ".stp-collapse"));
    task::tick().await;
    assert!(common::absent(&board.root, ".popover"), "collapsed");
    common::click(&common::one(&board.root, ".stp-pill"));
    task::tick().await;
    assert!(common::absent(&board.root, ".popover"), "expanded again");
}

/// Lucky! 01080: *"Fast. Play when you would fail a skill test. Get +2 to your
/// skill value for that test."* In its `when` window the panel says by how much
/// the test is failing, and the strip carrying the prompt does not.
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
    let board = common::mount_game(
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
        "the strip doesn't say how the test stands"
    );
}

#[wasm_bindgen_test]
async fn renders_token_total_and_outcome_after_resolution() {
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;

    let panel = the_panel(&board);
    assert_eq!(
        common::text_of(&panel, ".stp-token"),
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
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    let game = testing(0);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    // The Tablet is revealed and its ST.4 damage suspends for the assign prompt:
    // no outcome yet.
    let game = revealing(game, ChaosToken::Tablet, TokenResolution::Modifier(-2));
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
        &deciding(game, test_support::resolved_test(1, 3)),
        vec![Event::SkillTestFailed {
            investigator: INV,
            skill: SkillKind::Willpower,
            reason: FailureReason::Total,
            total: 1,
            difficulty: 3,
            by: 2,
        }],
        acknowledge_pause(),
    );
    task::tick().await;

    let panel = the_panel(&board);
    let line = common::one(&panel, ".stp-token");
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
        common::text_of(&line, ".stp-resolution"),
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
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    let game = testing(0);
    apply(
        &board,
        &game,
        vec![started(SkillKind::Willpower, 3)],
        EngineOutcome::Done,
    );
    // The resolution, with no `ChaosTokenRevealed` before it.
    apply(
        &board,
        &deciding(game, test_support::resolved_test(4, 3)),
        vec![succeeded(1)],
        acknowledge_pause(),
    );
    task::tick().await;

    assert_eq!(
        common::text_of(&the_panel(&board), ".stp-token"),
        "Chaos token: —",
        "no token drawn shows the em dash"
    );
}

#[wasm_bindgen_test]
async fn its_confirm_submits_the_acknowledge() {
    let mut board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let confirms = board
        .root
        .query_selector_all(".stp-confirm, .confirm")
        .expect("query")
        .length();
    assert_eq!(confirms, 1, "the panel's Confirm is the pause's only one");

    confirm(&board)
        .expect("the panel carries the pause's Confirm")
        .click();
    task::tick().await;
    assert_eq!(common::submitted(&mut board), InputResponse::Confirm);
}

/// The result is public; the pause is the answering account's to advance.
#[wasm_bindgen_test]
async fn an_account_not_answering_the_pause_sees_the_result_without_a_confirm() {
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    common::another_account_answers(&board).await;

    let text = the_panel(&board).text_content().unwrap_or_default();
    assert!(text.contains("Succeeded by 2"), "shows outcome: {text}");
    assert!(confirm(&board).is_none(), "but no Confirm");
}

/// After the Confirm the test goes on to ST.7, where the performer orders the
/// results: the result stays on screen, so that pick has its context, and the
/// Confirm is gone with the pause.
#[wasm_bindgen_test]
async fn after_the_confirm_the_result_is_still_shown_at_st7() {
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    apply(
        &board,
        &decided(0),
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
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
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
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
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
    let mut board = common::mount_game(testing(0), EngineOutcome::Done).await;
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

fn style_of(el: &Element) -> String {
    el.get_attribute("style").unwrap_or_default()
}

/// The panel can be dragged aside, by its inset properties and never by a
/// `transform`, which would misplace the context menus inside it. Dragging must
/// not break the way out: the Confirm still submits after the panel has moved.
#[wasm_bindgen_test]
async fn its_confirm_still_submits_after_the_panel_has_been_dragged() {
    let mut board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let panel = the_panel(&board);

    common::drag(&panel, (200, 200), (320, 140)).await;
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
    assert_eq!(common::submitted(&mut board), InputResponse::Confirm);
}

/// A press that lands on the Confirm button starts no gesture: the button is the
/// panel's only way out, and the drag surface must not swallow it.
#[wasm_bindgen_test]
async fn a_press_on_confirm_does_not_drag_the_panel() {
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    let panel = the_panel(&board);
    let button = confirm(&board).expect("the panel carries the pause's Confirm");

    common::drag(&button, (200, 200), (320, 140)).await;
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
    let board = common::mount_game(testing(0), EngineOutcome::Done).await;
    resolve_a_test(&board, 0, acknowledge_pause()).await;
    common::drag(&the_panel(&board), (200, 200), (320, 140)).await;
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
    let board = common::mount_game(testing(0), decision).await;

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
    assert_eq!(
        common::count(&board.root, "[class*='backdrop']"),
        1,
        "the one scrim is the decision modal's: the panel has none"
    );
}

/// A card modal opened during a test (a search under it) renders above the
/// panel.
#[wasm_bindgen_test]
async fn a_card_modal_opened_during_a_test_renders_above_the_panel() {
    common::inject_style();
    let game = with_test(
        GameStateBuilder::new()
            .with_registries(cards::TEST_REGISTRIES)
            .with_seat(seat(1).as_card(ROLAND).at(HERE).discard([GUTS]))
            .with_location(location(HERE))
            .open_turn(INV)
            .build(),
        0,
        SkillKind::Willpower,
    );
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
    let board = common::mount_game(game, search).await;

    let panel = z_index(&the_panel(&board));
    let modal = z_index(&common::one(&board.root, ".card-modal"));
    assert!(
        panel < modal,
        "the card modal ({modal}) is above the panel ({panel})"
    );
}

/// While the panel is up, a helper's hand stays theirs to commit from: the
/// commit goes through the dock and the engine takes it. Rotting Remains 01163,
/// *"Revelation - Test \[willpower\] (3)."*, with Guts 01089 in hand.
#[wasm_bindgen_test]
async fn a_hand_card_in_the_dock_can_be_committed_while_the_panel_is_up() {
    let state = GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(ROLAND)
                .actions(1)
                .hand([GUTS])
                .deck(["01020", "01021"]),
        )
        .with_round(1)
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(1)]))
        .with_encounter_deck([ROTTING_REMAINS])
        .with_interactive_acknowledge(true)
        .build();
    let seeded = test_support::TestSession::new(state, cards::TEST_REGISTRIES)
        .take(&TurnAction::Resource { investigator: INV })
        .finish();
    let mut h = Harness::mount(seeded.state, seeded.outcome).await;
    h.find(".turn-control").click();
    h.pump().await;
    h.find(".encounter-draw").click();
    h.pump().await;
    h.find(".drawn-card-resolve").click();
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

/// While the panel is up, the board takes clicks: the panel doesn't cover a
/// location's node, so a click at the node's centre lands on the node, whose
/// option opens its menu, and the menu submits.
#[wasm_bindgen_test]
async fn a_board_entity_can_be_clicked_while_the_panel_is_up() {
    common::inject_style();
    let outcome = test_support::awaiting_pick_single_with(
        "Choose a location",
        vec![ChoiceOption::new(OptionId(0), "Investigate").at(OptionTarget::Location(HERE))],
    );
    let mut board = common::mount_game(testing(0), outcome).await;
    assert!(panel(&board).is_some(), "the panel is up");

    let node = common::one(&board.root, ".map-location .menu-hit");
    let hit = common::hit_at_centre(&node).expect("the node's centre is on screen");
    assert!(
        node.contains(Some(&hit)),
        "a click at the node's centre lands on the node, not on <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );
    assert!(
        hit.closest(".skill-test-panel").expect("closest").is_none(),
        "the panel doesn't cover the node"
    );

    common::click(&node);
    task::tick().await;
    common::click(&common::one(&board.root, ".context-menu .menu-item"));
    task::tick().await;
    assert_eq!(
        common::submitted(&mut board),
        InputResponse::PickSingle(OptionId(0))
    );
}

/// `el`'s computed `z-index`.
fn z_index(el: &Element) -> i32 {
    common::computed(el, "z-index")
        .parse()
        .unwrap_or_else(|_| panic!("{} is positioned", el.class_name()))
}
