//! Where the skill-test panel sits and how it grows, measured against the
//! shipped `style.css`.
//!
//! The panel hangs from the board's top left corner, level with the scenario
//! row, at one width, so a card committed or a result arriving moves nothing
//! already on it.
//!
//! The running example is [`common::skill_test`]'s: Roland Banks's Willpower
//! test against 3, with Daisy Walker beside him.
#![cfg(target_arch = "wasm32")]

use card_dsl::dsl::Determination;
use game_core::engine::{ChoiceOption, EngineOutcome, InputRequest, OptionId, Responder};
use game_core::event::{Event, FailureReason, SuccessReason};
use game_core::state::{
    ChaosToken, GameState, InvestigatorId, ResolvedTest, SkillKind, SkillTestId, TokenResolution,
};
use game_core::test_support;
use leptos::prelude::*;
use leptos::task;
use protocol::SignedIn;
use wasm_bindgen_test::*;
use web::store::StripEntry;

use crate::common::skill_test::{self, DAISY, FEARLESS, GUTS, ROLAND};
use crate::common::{self, BoardHandle};

/// Measurements agree to within this many pixels (sub-pixel rounding).
const SLACK: f64 = 1.0;

/// More cards than fit the panel side by side: Daisy's Fearless 01067, and
/// Roland's Guts 01089, Unexpected Courage 01093, Dodge 01023 and Dynamite Blast
/// 01024.
const FIVE_CARDS: [(&str, InvestigatorId); 5] = [
    (FEARLESS, DAISY),
    (GUTS, ROLAND),
    ("01093", ROLAND),
    ("01023", ROLAND),
    ("01024", ROLAND),
];

/// A box on screen, in pixels.
#[derive(Clone, Copy, Debug)]
struct Place {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Place {
    fn width(self) -> f64 {
        self.right - self.left
    }

    /// Whether this box starts at the corner `other` starts at.
    fn starts_with(self, other: Place) -> bool {
        close(self.left, other.left) && close(self.top, other.top)
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SLACK
}

/// Where the first element matching each of `selectors` is on `board`, all at
/// one moment, with the board laid out as the app lays it out.
fn places<const N: usize>(board: &BoardHandle, selectors: [&str; N]) -> [Place; N] {
    common::alone_on_the_page(&board.root, || {
        selectors.map(|selector| {
            let rect = common::rect(&board.root, selector);
            Place {
                left: rect.left(),
                top: rect.top(),
                right: rect.right(),
                bottom: rect.bottom(),
            }
        })
    })
}

/// ST.2's commit prompt, asked of Roland.
fn commit_prompt() -> EngineOutcome {
    test_support::awaiting_commit_input("Commit cards", &[])
}

/// The board on `game`, whose test has just started, at Roland's commit.
async fn at_the_commit(game: &GameState) -> BoardHandle {
    common::inject_style();
    let board = common::mount_game(game.clone(), EngineOutcome::Done).await;
    skill_test::apply(
        &board,
        game,
        vec![skill_test::started(SkillKind::Willpower, 3)],
        commit_prompt(),
    );
    task::tick().await;
    board
}

/// Take `board` from its commit to the acknowledge pause of `game`'s test, an
/// automatic failure by 3.
async fn resolve(board: &BoardHandle, game: &GameState) {
    let decided = skill_test::deciding(
        skill_test::revealing(
            game.clone(),
            ChaosToken::AutoFail,
            TokenResolution::AutoFail,
        ),
        ResolvedTest {
            determination: Some(Determination::AutomaticFailure),
            ..test_support::resolved_test(0, 3)
        },
    );
    skill_test::apply(
        board,
        &decided,
        vec![
            Event::ChaosTokenRevealed {
                token: ChaosToken::AutoFail,
                resolution: TokenResolution::AutoFail,
            },
            Event::SkillTestFailed {
                investigator: ROLAND,
                skill: SkillKind::Willpower,
                reason: FailureReason::AutoFail,
                total: 0,
                difficulty: 3,
                by: 3,
            },
        ],
        skill_test::acknowledge_pause(),
    );
    task::tick().await;
}

/// Fearless 01067 and Guts 01089 are committed, and the result comes in: each
/// adds to the panel below its header, which stays where it was at ST.2, in a
/// panel no wider than it was.
#[wasm_bindgen_test]
async fn the_header_and_the_panels_width_hold_through_commits_and_the_result() {
    let before = skill_test::testing_with_committed(&[]);
    let committed = skill_test::fearless_and_guts_committed();
    let board = at_the_commit(&before).await;
    let measure = || {
        places(
            &board,
            [".stp-header", ".skill-test-panel", ".scenario-row"],
        )
    };

    let [header, panel, row] = measure();
    assert!(
        close(panel.top, row.top),
        "the panel starts level with the scenario row: {panel:?}, {row:?}"
    );
    skill_test::apply(&board, &committed, vec![], commit_prompt());
    task::tick().await;
    let with_cards = measure();
    resolve(&board, &committed).await;
    let with_result = measure();

    for (moment, [header_then, panel_then, _]) in [
        ("with cards committed", with_cards),
        ("with the result", with_result),
    ] {
        assert!(
            header_then.starts_with(header),
            "{moment}, the header is at {header_then:?}, not {header:?}"
        );
        assert!(
            close(panel_then.width(), panel.width()),
            "{moment}, the panel is {}px wide, not {}px",
            panel_then.width(),
            panel.width()
        );
        assert!(
            panel_then.bottom > panel.bottom,
            "{moment}, the panel has grown downward"
        );
    }
}

/// Five committed cards stay on one row, as tall as a single card's, which
/// scrolls sideways to the last of them.
#[wasm_bindgen_test]
async fn more_committed_cards_than_fit_stay_on_one_row_that_scrolls() {
    let one_card = [(FEARLESS, DAISY)];
    let board = at_the_commit(&skill_test::testing_with_committed(&one_card)).await;
    let row_height = || {
        common::alone_on_the_page(&board.root, || {
            common::one(&board.root, ".stp-committed").client_height()
        })
    };
    let one_card_tall = row_height();
    skill_test::apply(
        &board,
        &skill_test::testing_with_committed(&FIVE_CARDS),
        vec![],
        commit_prompt(),
    );
    task::tick().await;

    assert_eq!(row_height(), one_card_tall, "the row is one card tall");
    common::alone_on_the_page(&board.root, || {
        let row = common::one(&board.root, ".stp-committed");
        let cards = common::all(&row, ".committed-card");
        assert_eq!(cards.len(), 5);
        let room = row.get_bounding_client_rect();
        let last = || cards[4].get_bounding_client_rect();
        assert!(
            last().left() >= room.right(),
            "the last card starts past the row's end"
        );
        row.set_scroll_left(row.scroll_width());
        assert!(
            last().right() <= room.right() + SLACK,
            "scrolling the row brings it in: {} of {}",
            last().right(),
            room.right()
        );
    });
}

/// At the acknowledge pause, Confirm is beside the total and the outcome, not
/// under them.
#[wasm_bindgen_test]
async fn confirm_is_to_the_right_of_the_result_and_level_with_it() {
    let game = skill_test::fearless_and_guts_committed();
    let board = at_the_commit(&game).await;
    resolve(&board, &game).await;

    let [total, outcome, confirm] = places(&board, [".stp-total", ".stp-outcome", ".stp-confirm"]);
    assert!(
        confirm.left >= total.right && confirm.left >= outcome.right,
        "Confirm ({confirm:?}) is right of the total ({total:?}) and the outcome ({outcome:?})"
    );
    assert!(
        confirm.top >= total.top && confirm.bottom <= outcome.bottom,
        "and between the top of one and the bottom of the other"
    );
}

/// The lead choosing where a Swarm of Rats moves, from two locations.
fn lead_decides() -> EngineOutcome {
    test_support::awaiting_request(
        InputRequest::pick_single(
            "The lead investigator chooses where Swarm of Rats moves.",
            vec![
                ChoiceOption::new(OptionId(0), "Hallway"),
                ChoiceOption::new(OptionId(1), "Cellar"),
            ],
        )
        .answered_by(Responder::Lead(ROLAND)),
    )
}

/// Bring up the line above the board that `line` selects, on a board at Roland's
/// commit.
async fn bring_up(board: &BoardHandle, line: &str) {
    match line {
        ".start-strip" => board.store.update(|s| {
            s.start_strip = Some(vec![StripEntry {
                investigator: "Roland Banks".to_string(),
                member: "You".to_string(),
                lead: true,
            }]);
        }),
        ".waiting-strip" => common::another_account_answers(board).await,
        ".lead-strip" => board.store.update(|s| s.outcome = Some(lead_decides())),
        ".lead-waiting" => {
            board.store.update(|s| s.outcome = Some(lead_decides()));
            common::another_account_answers(board).await;
        }
        other => panic!("no such line: {other}"),
    }
    task::tick().await;
}

/// A line that comes up above the board during a test starts to the right of
/// the panel, expanded or collapsed, and leaves the panel where it was: the
/// waiting strip, the line naming the lead everyone waits for, each with its
/// reassign button, the lead's strip and its buttons, and the roster Start froze.
#[wasm_bindgen_test]
async fn a_line_above_the_board_starts_to_the_right_of_the_panel_without_moving_it() {
    for (line, controls) in [
        (".waiting-strip", 1),
        (".lead-strip", 2),
        (".lead-waiting", 1),
        (".start-strip", 1),
    ] {
        for collapsed in [false, true] {
            let at = format!("{line}, collapsed: {collapsed}");
            let board = at_the_commit(&skill_test::fearless_and_guts_committed()).await;
            if collapsed {
                common::click(&common::one(&board.root, ".stp-collapse"));
                task::tick().await;
            }
            let [before] = places(&board, [".skill-test-panel"]);
            assert!(common::absent(&board.root, line), "{at}: not up yet");

            bring_up(&board, line).await;

            assert_eq!(
                common::count(&board.root, ".skill-test-panel.collapsed"),
                u32::from(collapsed),
                "{at}: the panel is as it was left"
            );
            let [panel, strip] = places(&board, [".skill-test-panel", line]);
            assert!(
                panel.starts_with(before) && close(panel.width(), before.width()),
                "{at}: the panel is at {panel:?}, not {before:?}"
            );
            assert!(
                strip.left >= panel.right,
                "{at}: the line ({strip:?}) isn't under the panel ({panel:?})"
            );
            let buttons = common::all(&board.root, &format!("{line} button"));
            assert_eq!(buttons.len(), controls, "{at}: its controls");
            for button in buttons {
                assert_eq!(
                    common::hit_at_centre(&button).as_ref(),
                    Some(&button),
                    "{at}: a click on {:?} lands on it",
                    button.text_content()
                );
            }
        }
    }
}

/// Where a drag starts.
const FROM: (i32, i32) = (200, 200);
/// Where it ends, 120px right and 60px down.
const TO: (i32, i32) = (320, 260);

/// A drag carries the panel with the pointer, and the next test's panel opens
/// back in the top left corner.
#[wasm_bindgen_test]
async fn the_next_tests_panel_opens_where_the_last_ones_did_before_its_drag() {
    let board = at_the_commit(&skill_test::fearless_and_guts_committed()).await;
    let [corner] = places(&board, [".skill-test-panel"]);

    common::drag(&common::one(&board.root, ".skill-test-panel"), FROM, TO).await;
    let [dragged] = places(&board, [".skill-test-panel"]);
    assert!(
        close(dragged.left, corner.left + 120.0) && close(dragged.top, corner.top + 60.0),
        "the panel follows the pointer: from {corner:?} to {dragged:?}"
    );

    skill_test::apply(
        &board,
        &skill_test::testing_with(SkillTestId(1), &[]),
        vec![skill_test::started(SkillKind::Willpower, 3)],
        commit_prompt(),
    );
    task::tick().await;
    let [next] = places(&board, [".skill-test-panel"]);
    assert!(
        next.starts_with(corner),
        "the next test's panel is at {next:?}, not {corner:?}"
    );
}

/// The row's scrollbar is the row's own, so a press on it scrolls the cards and
/// doesn't drag the panel. A press on a card in the row still drags it.
#[wasm_bindgen_test]
async fn scrolling_the_committed_cards_does_not_drag_the_panel() {
    let board = at_the_commit(&skill_test::testing_with_committed(&FIVE_CARDS)).await;
    let [corner] = places(&board, [".skill-test-panel"]);

    common::drag(&common::one(&board.root, ".stp-committed"), FROM, TO).await;
    let [scrolled] = places(&board, [".skill-test-panel"]);
    assert!(scrolled.starts_with(corner), "the panel stays put");

    common::drag(&common::one(&board.root, ".committed-card"), FROM, TO).await;
    let [dragged] = places(&board, [".skill-test-panel"]);
    assert!(!dragged.starts_with(corner), "a card drags the panel");
}

/// The windows the finished panel is measured in, as the width and height of the
/// page: full-screen laptops and a desktop, then short windows of each.
const WINDOWS: [(u32, u32); 7] = [
    (1920, 1080),
    (1600, 900),
    (1366, 768),
    (1280, 720),
    (1920, 900),
    (1600, 700),
    (1366, 620),
];

/// Shrivelling 01060 attacks the Ghoul Priest 01116, more cards are committed
/// than fit, so their row has its scrollbar, and the test succeeds automatically
/// by 10, whose outcome takes two lines beside Confirm. The panel, as tall as a
/// test makes it, ends above the dock, under the header of a signed-in account
/// and in each window.
#[wasm_bindgen_test]
async fn a_finished_panel_with_both_rows_of_pictures_ends_above_the_dock() {
    let game = skill_test::naming(
        skill_test::testing_with_committed(&FIVE_CARDS),
        Some("01060"),
        Some("01116"),
    );
    let board = at_the_commit(&game).await;
    let result = vec![
        Event::ChaosTokenRevealed {
            token: ChaosToken::ElderSign,
            resolution: TokenResolution::ElderSign,
        },
        Event::SkillTestSucceeded {
            investigator: ROLAND,
            skill: SkillKind::Willpower,
            reason: SuccessReason::AutoSuccess,
            total: 10,
            difficulty: 0,
            margin: 10,
        },
    ];
    let decided = skill_test::deciding(
        skill_test::revealing(game, ChaosToken::ElderSign, TokenResolution::ElderSign),
        ResolvedTest {
            determination: Some(Determination::AutomaticSuccess),
            ..test_support::resolved_test(10, 0)
        },
    );
    skill_test::apply(&board, &decided, result, skill_test::acknowledge_pause());
    board.store.update(|s| {
        s.account = Some(SignedIn {
            account_id: common::YOU,
            display_name: "You".to_string(),
        });
    });
    task::tick().await;
    for (width, height) in WINDOWS {
        common::in_a_window(&board, (width, height), |page| {
            let at = format!("{width}x{height}");
            let rect = |selector| common::rect(page, selector);
            assert_eq!(common::count(page, ".stp-picture"), 2, "{at}: the pictures");
            assert_eq!(common::count(page, ".committed-card"), 5, "{at}: the cards");
            let pictured = rect(".stp-picture .card-image").height();
            assert!(
                (pictured - rect(".committed-card .card-image").height()).abs() <= SLACK,
                "{at}: the pictures and the committed cards are one size"
            );
            assert!(pictured >= 40.0, "{at}: a picture is {pictured}px tall");
            let outcome = rect(".stp-outcome").height();
            let header = rect(".stp-header").height();
            assert!(outcome >= 1.9 * header, "{at}: the outcome takes two lines");
            let (panel, dock) = (rect(".skill-test-panel").bottom(), rect(".dock").top());
            assert!(
                panel <= dock,
                "{at}: the panel ends at {panel}, under the dock's top at {dock}"
            );
        })
        .await;
    }
}

/// A press on a card image is the panel's, not the image's, whose own drag the
/// browser would start in place of the panel's: on a picture at the panel's top
/// and on a committed card alike.
#[wasm_bindgen_test]
async fn a_press_on_a_card_image_drags_the_panel() {
    let game = skill_test::naming(
        skill_test::fearless_and_guts_committed(),
        Some("01060"),
        None,
    );
    for card in [".stp-picture", ".committed-card"] {
        let board = at_the_commit(&game).await;
        let [corner] = places(&board, [".skill-test-panel"]);
        let host = common::one(&board.root, card);
        let image = common::one(&host, ".card-image > img");
        let pressed = common::hit_at_centre(&image).expect("the image is on screen");

        assert_ne!(pressed, image, "{card}: the press isn't the image's");
        assert!(host.contains(Some(&pressed)), "{card}: it is on the card");
        common::drag(&pressed, FROM, TO).await;
        let [dragged] = places(&board, [".skill-test-panel"]);
        assert!(!dragged.starts_with(corner), "{card}: it drags the panel");
    }
}
