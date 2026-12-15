//! The assign prompt: one deal of damage and horror laid out with + and − on
//! the cards that can take it, and sent whole by the strip's Confirm.
//!
//! The running example is Ghoul Priest 01116's attack on Roland Banks 01001 for
//! 2 damage and 2 horror, with Beat Cop 01018 (health 2, sanity 2) and
//! Bulletproof Vest 01094 (health 4, no sanity) to help. Each prompt is built by
//! hand, so that a test states the amounts and limits it is about;
//! `assigned_harm` lays out one the engine asks.
#![cfg(target_arch = "wasm32")]

use game_core::engine::{
    ChoiceOption, EngineOutcome, HarmAmount, InputRequest, OptionId, OptionTarget, Responder,
};
use game_core::state::{Assignment, CardInstanceId, GameState, GameStateBuilder, InvestigatorId};
use game_core::test_support::{self, seat, BoardLookup as _, CardSetup, SeatCard};
use leptos::prelude::*;
use leptos::task;
use protocol::event_log::Answered;
use protocol::lobby::Member;
use protocol::logged_answer::LoggedResponse;
use protocol::{Applied, LogPosition, Refusal, ServerMessage};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_test::*;
use web::store;
use web_sys::{Element, HtmlButtonElement};

use crate::common::{self, harm_tokens, BoardHandle, WarnCapture, YOU};
use crate::double_click;
use crate::lobby::{self, SAM};
use crate::tabs::{self, AGNES, ALEX, DAISY, ROLAND};

const BEAT_COP: &str = "01018";
const VEST: &str = "01094";
/// Roland's .38 Special: an asset that can take neither.
const SPECIAL: &str = "01006";

/// Roland with `harm` (damage, horror) on him and `in_play`, beside Agnes
/// Baker with a Beat Cop of her own, and Daisy Walker.
fn game<C: Into<SeatCard>>(harm: (u8, u8), in_play: impl IntoIterator<Item = C>) -> GameState {
    GameStateBuilder::new()
        .with_registries(cards::TEST_REGISTRIES)
        .with_seat(
            seat(ROLAND.0)
                .as_card("01001")
                .harm(harm.0, harm.1)
                .in_play(in_play),
        )
        .with_seat(seat(AGNES.0).as_card("01004").in_play([BEAT_COP]))
        .with_seat(seat(DAISY.0).as_card("01002"))
        .build()
}

/// Ghoul Priest's attack on `investigator`, asking for `asked`: an option for
/// each of `cards`, by its code and what it can take, and one for the
/// investigator, who can take all of it.
fn attack(
    game: &GameState,
    investigator: InvestigatorId,
    asked: HarmAmount,
    cards: &[(&str, HarmAmount)],
) -> EngineOutcome {
    let named = |code: &str| {
        let card = cards::TEST_REGISTRY
            .metadata_for(&code.into())
            .expect("a corpus card");
        card.name.clone()
    };
    let assets = cards
        .iter()
        .map(|(code, limit)| (named(code), game.card(investigator, *code), *limit));
    let own = (
        game.name_of(investigator),
        game.investigator_card(investigator),
        asked,
    );
    let options = (0..)
        .zip(assets.chain([own]))
        .map(|(id, (name, card, limit))| {
            ChoiceOption::new(OptionId(id), name)
                .at(card)
                .limited_to(limit)
        })
        .collect();
    test_support::awaiting_request(
        InputRequest::assign(
            format!("Ghoul Priest attacks: assign {asked}"),
            options,
            asked,
        )
        .answered_by(Responder::Investigator(investigator)),
    )
}

/// Roland, with 1 horror on him, attacked for 2 damage and 2 horror with a Beat
/// Cop, who can take 2 and 2, and his .38 Special.
async fn beside_beat_cop() -> BoardHandle {
    common::inject_style();
    let game = game((0, 1), [BEAT_COP, SPECIAL]);
    let outcome = attack(
        &game,
        ROLAND,
        HarmAmount::new(2, 2),
        &[(BEAT_COP, HarmAmount::new(2, 2))],
    );
    common::mount_game(game, outcome).await
}

/// The button `class` beside `slot`'s `kind` token.
fn button(slot: &Element, kind: &str, class: &str) -> HtmlButtonElement {
    let token = harm_tokens::token(slot, kind);
    common::one(&token.parent_element().expect("a parent"), class)
        .dyn_into()
        .expect("a button")
}

fn plus(slot: &Element, kind: &str) -> HtmlButtonElement {
    button(slot, kind, ".step--plus")
}

fn minus(slot: &Element, kind: &str) -> HtmlButtonElement {
    button(slot, kind, ".step--minus")
}

/// Whether the player sees `button`: a hidden one keeps its box.
fn visible(button: &HtmlButtonElement) -> bool {
    common::computed(button, "visibility") == "visible"
}

async fn press(button: &HtmlButtonElement) {
    button.click();
    task::tick().await;
}

fn confirm(board: &BoardHandle) -> HtmlButtonElement {
    common::one(&board.root, ".dock .prompt-strip .confirm")
        .dyn_into()
        .expect("a button")
}

/// The names of the loose tokens in the strip, in order.
fn left(board: &BoardHandle) -> Vec<String> {
    common::all(&board.root, ".dock .prompt-strip .loose-token")
        .iter()
        .map(|token| {
            let name = token.get_attribute("aria-label").expect("a name");
            common::assert_named(token, &name);
            name
        })
        .collect()
}

#[wasm_bindgen_test]
async fn a_loose_token_opens_what_it_is() {
    let board = beside_beat_cop().await;
    let strip = common::one(&board.root, ".dock .prompt-strip");
    let tokens = common::all(&strip, ".loose-token");
    assert_eq!(tokens.len(), 4);
    for (token, text) in tokens
        .iter()
        .zip(["1 damage", "1 damage", "1 horror", "1 horror"])
    {
        common::hover(token).await;
        assert_eq!(common::only_popover(&strip), text);
        common::unhover(token).await;
        assert!(common::absent(&strip, ".popover"), "closed again");
    }
}

/// Damage on Roland and horror on Beat Cop before the cop's damage: the answer
/// still names the cards in the order the prompt offers them.
#[wasm_bindgen_test]
async fn a_whole_deal_is_laid_out_on_the_cards_and_sent_by_confirm() {
    let mut board = beside_beat_cop().await;
    let (cop, roland) = (
        harm_tokens::slot(&board, "Beat Cop"),
        harm_tokens::investigator_slot(&board),
    );

    let strip = common::one(&board.root, ".dock .prompt-strip");
    assert_eq!(
        common::text_of(&strip, ".prompt"),
        "Ghoul Priest attacks: assign 2 damage and 2 horror"
    );
    assert_eq!(
        left(&board),
        ["1 damage", "1 damage", "1 horror", "1 horror"]
    );
    assert!(confirm(&board).disabled());

    press(&plus(&roland, "damage")).await;
    assert_eq!(left(&board), ["1 damage", "1 horror", "1 horror"]);
    harm_tokens::assert_token(&roland, "damage", "1", "0 damage placed, 1 assigned", true);
    press(&plus(&cop, "horror")).await;
    press(&plus(&roland, "horror")).await;
    harm_tokens::assert_token(&roland, "horror", "2", "1 horror placed, 1 assigned", true);
    assert!(confirm(&board).disabled(), "1 damage is left");
    press(&plus(&cop, "damage")).await;

    assert!(left(&board).is_empty());
    assert_eq!(common::text_of(&strip, ".left-to-assign"), "All assigned");
    assert!(!confirm(&board).disabled());
    assert!(board.rx.try_recv().is_err(), "nothing sent yet");

    press(&confirm(&board)).await;
    assert_eq!(
        common::submitted(&mut board),
        test_support::assign_by_id(&[(0, 1, 1), (1, 1, 1)])
    );
    assert!(board.rx.try_recv().is_err(), "sent once");
}

/// Roland alone takes the horror, the Vest has no sanity, and the .38 Special
/// is not offered. A kind the prompt doesn't ask about has no buttons either.
#[wasm_bindgen_test]
async fn only_offered_cards_have_buttons_and_only_for_what_they_can_take() {
    common::inject_style();
    let steppers = |slot: &Element| common::count(slot, ".stepper");
    let cards = [VEST, BEAT_COP, SPECIAL];
    let offered = [
        (VEST, HarmAmount::new(4, 0)),
        (BEAT_COP, HarmAmount::new(2, 1)),
    ];

    let board = game((0, 0), cards);
    let outcome = attack(&board, ROLAND, HarmAmount::new(2, 1), &offered);
    let board = common::mount_game(board, outcome).await;
    assert_eq!(steppers(&harm_tokens::investigator_slot(&board)), 2);
    assert_eq!(steppers(&harm_tokens::slot(&board, "Beat Cop")), 2);
    let vest = harm_tokens::slot(&board, "Bulletproof Vest");
    assert_eq!(steppers(&vest), 1);
    assert!(!plus(&vest, "damage").disabled());
    assert_eq!(
        steppers(&harm_tokens::slot(&board, "Roland's .38 Special")),
        0
    );

    let board = game((0, 2), cards);
    let offered = offered.map(|(code, limit)| (code, HarmAmount::new(limit.damage, 0)));
    let outcome = attack(&board, ROLAND, HarmAmount::new(2, 0), &offered);
    let board = common::mount_game(board, outcome).await;
    let roland = harm_tokens::investigator_slot(&board);
    assert_eq!(steppers(&roland), 1);
    harm_tokens::assert_token(
        &roland,
        "horror",
        "2",
        "2 horror out of 5 maximum sanity",
        false,
    );
    assert_eq!(steppers(&harm_tokens::slot(&board, "Beat Cop")), 1);
}

/// 5 damage and a Beat Cop with 1 on him, who can take 1 more. An untouched
/// token shows what is placed, or a faded 0.
#[wasm_bindgen_test]
async fn plus_stops_at_the_limit_and_minus_at_what_is_placed() {
    common::inject_style();
    let state = game((0, 0), [(BEAT_COP, test_support::damage(1))]);
    let outcome = attack(
        &state,
        ROLAND,
        HarmAmount::new(3, 1),
        &[(BEAT_COP, HarmAmount::new(1, 1))],
    );
    let board = common::mount_game(state, outcome).await;
    let (cop, roland) = (
        harm_tokens::slot(&board, "Beat Cop"),
        harm_tokens::investigator_slot(&board),
    );

    harm_tokens::assert_token(&roland, "damage", "0", "0 damage", false);
    assert_eq!(
        common::computed(&harm_tokens::token(&roland, "damage"), "opacity"),
        "0.65"
    );
    harm_tokens::assert_token(&cop, "damage", "1", "1 damage", false);
    assert!(!visible(&minus(&cop, "damage")), "what is placed stays");

    press(&plus(&cop, "damage")).await;
    harm_tokens::assert_token(&cop, "damage", "2", "1 damage placed, 1 assigned", true);
    assert!(plus(&cop, "damage").disabled(), "at the cop's limit");
    assert!(visible(&plus(&cop, "damage")));
    assert!(visible(&minus(&cop, "damage")));
    assert!(!plus(&roland, "damage").disabled());

    press(&minus(&cop, "damage")).await;
    harm_tokens::assert_token(&cop, "damage", "1", "1 damage", false);
    assert!(!visible(&minus(&cop, "damage")));
    assert!(!plus(&cop, "damage").disabled());

    for _ in 0..3 {
        press(&plus(&roland, "damage")).await;
    }
    assert!(plus(&roland, "damage").disabled(), "none left");
    assert!(plus(&cop, "damage").disabled(), "none left");
    assert!(!plus(&cop, "horror").disabled(), "horror is left");
}

/// Roland's 2 horror were settled before the prompt: every account sees them
/// assigned, with no buttons. What he is laying out, and the buttons, only his
/// own account sees.
#[wasm_bindgen_test]
async fn a_settled_kind_shows_assigned_and_only_the_answering_account_lays_out() {
    common::inject_style();
    for you in [YOU, SAM, ALEX] {
        let game = game((0, 1), [VEST]);
        let outcome = attack(
            &game,
            ROLAND,
            HarmAmount::new(2, 0),
            &[(VEST, HarmAmount::new(4, 0))],
        );
        let game = harm_tokens::dealing(game, [(ROLAND, harm_tokens::to_investigator(0, 2))]);
        let board = tabs::mount_table_at(you, game, outcome).await;
        // The waiting strip shows while the open tab isn't the one asked.
        common::click_tab(&board.root, "Daisy Walker").await;
        let waiting = lobby::texts(&board, ".waiting-strip");
        common::click_tab(&board.root, "Roland Banks").await;
        let roland = harm_tokens::investigator_slot(&board);

        harm_tokens::assert_token(&roland, "horror", "3", "1 horror placed, 2 assigned", true);
        let steppers = common::count(&board.root, ".stepper");
        if you == YOU {
            assert_eq!(steppers, 2, "Roland's damage and the Vest's");
            assert_eq!(left(&board), ["1 damage", "1 damage"]);
            continue;
        }
        assert_eq!(steppers, 0);
        assert!(common::absent(&roland, ".corner-badge--damage"));
        assert!(common::absent(&board.root, ".prompt-strip, .loose-token"));
        assert_eq!(
            waiting,
            ["Waiting for Tal: Roland Banks: Ghoul Priest attacks: assign 2 damage"]
        );
    }
}

/// A chaos token named in the prompt is drawn as its glyph (codepoint `n`), on
/// Roland's own strip and on the one that waits for him. The account and
/// investigator names before it there are literal, so Tal's new name, which
/// reads as a symbol, isn't drawn as one.
#[wasm_bindgen_test]
async fn a_token_in_the_prompt_is_drawn_as_its_glyph_and_a_name_is_not() {
    common::inject_style();
    for (you, strip, says) in [
        (YOU, ".prompt-strip .prompt", "n: assign 1 horror"),
        (
            SAM,
            ".waiting-strip",
            "Waiting for [skull] <b>Tal</b>: Roland Banks: n: assign 1 horror",
        ),
    ] {
        let game = game((0, 0), [BEAT_COP]);
        let asked = HarmAmount::new(0, 1);
        let options = vec![
            ChoiceOption::new(OptionId(0), "Beat Cop")
                .at(game.card(ROLAND, BEAT_COP))
                .limited_to(asked),
            ChoiceOption::new(OptionId(1), "Roland Banks")
                .at(game.investigator_card(ROLAND))
                .limited_to(asked),
        ];
        let outcome = test_support::awaiting_request(
            InputRequest::assign("[cultist]: assign 1 horror", options, asked)
                .answered_by(Responder::Investigator(ROLAND)),
        );
        let board = tabs::mount_table_at(you, game, outcome).await;
        let renamed = Member {
            account: YOU,
            display_name: "[skull] <b>Tal</b>".to_owned(),
        };
        board
            .store
            .update(|state| store::reduce(state, ServerMessage::Members(vec![renamed])));
        task::tick().await;

        let strip = common::one(&board.root, strip);
        assert_eq!(strip.text_content().as_deref(), Some(says));
        assert_eq!(common::count(&strip, ".glyph"), 1);
        assert_eq!(common::count(&strip, ".glyph--cultist"), 1);
    }
}

/// On Roland, and on a Beat Cop ready, exhausted, and with a failed image:
/// the tokens sit where they do with no prompt, before and after a press.
#[wasm_bindgen_test]
async fn a_token_stays_where_it_is_when_its_buttons_appear() {
    common::inject_style();
    for (exhausted, failed) in [(false, false), (true, false), (false, true)] {
        let mut cop = test_support::damage(1).and(test_support::horror(1));
        if exhausted {
            cop = cop.and(test_support::exhausted());
        }
        let state = game((1, 1), [(BEAT_COP, cop)]);
        let cop = state.in_play(ROLAND, BEAT_COP);
        let outcome = attack(
            &state,
            ROLAND,
            HarmAmount::new(2, 2),
            &[(BEAT_COP, HarmAmount::new(1, 1))],
        );
        // A failed image shows no token but an assigned one.
        let still = if failed {
            let all = Assignment {
                asset_damage: [(cop, 1)].into(),
                asset_horror: [(cop, 1)].into(),
                ..harm_tokens::to_investigator(1, 1)
            };
            harm_tokens::dealing(state.clone(), [(ROLAND, all)])
        } else {
            state.clone()
        };
        let still = common::mount_game(still, EngineOutcome::Done).await;
        let asked = common::mount_game(state, outcome).await;
        for (card, still, asked) in [
            (
                "Roland",
                harm_tokens::investigator_slot(&still),
                harm_tokens::investigator_slot(&asked),
            ),
            (
                "the cop",
                harm_tokens::slot(&still, "Beat Cop"),
                harm_tokens::slot(&asked, "Beat Cop"),
            ),
        ] {
            if failed {
                for slot in [&still, &asked] {
                    common::fail_image(&common::one(slot, "img")).await;
                }
            }
            let was = harm_tokens::token_boxes(&still);
            let check = |when: &str| {
                let is = harm_tokens::token_boxes(&asked);
                assert!(
                    was.iter().zip(&is).all(|(a, b)| (a - b).abs() < 0.5),
                    "{card}, exhausted {exhausted}, failed {failed}, {when}: {was:?} to {is:?}"
                );
            };
            check("asked");
            for kind in ["damage", "horror"] {
                press(&plus(&asked, kind)).await;
            }
            check("assigned");
        }
    }
}

/// Check that a player can click `button`, once the row of cards in play it is
/// in, if any, is scrolled to it.
fn assert_clickable(button: &HtmlButtonElement, what: &str) {
    let hit = common::alone_on_the_page(button, || {
        let row = button.closest(".in-play .card-row").expect("closest");
        if let Some(row) = row {
            let (view, at) = (
                row.get_bounding_client_rect(),
                button.get_bounding_client_rect(),
            );
            let below = (at.bottom() - view.bottom()).max(0.0);
            let above = (at.top() - view.top()).min(0.0);
            #[expect(clippy::cast_possible_truncation, reason = "a scroll distance")]
            row.set_scroll_top(row.scroll_top() + (below.ceil() + above.floor()) as i32);
        }
        common::hit_at(button)
    });
    let hit = hit.unwrap_or_else(|| panic!("{what} is off the screen"));
    let button: &Element = button;
    assert!(
        button.contains(Some(&hit)),
        "{what}: the click lands on <{}.{}>",
        hit.tag_name(),
        hit.class_name()
    );
}

/// Every button of a ready and an exhausted card, laid over the card's edge and
/// the box's, takes a click.
#[wasm_bindgen_test]
async fn the_buttons_show_past_the_cards_edge_and_the_boxs() {
    common::inject_style();
    let cops = [test_support::exhausted(), CardSetup::default()];
    let state = game((0, 0), cops.map(|cop| (BEAT_COP, cop)));
    let cards = &state.investigators[&ROLAND].cards_in_play;
    let ids: Vec<CardInstanceId> = cards.iter().map(|card| card.instance_id).collect();
    let options = (0..)
        .zip(&ids)
        .map(|(id, card)| {
            ChoiceOption::new(OptionId(id), "Beat Cop")
                .at(OptionTarget::CardInstance(*card))
                .limited_to(HarmAmount::new(2, 2))
        })
        .collect();
    let outcome = test_support::awaiting_request(
        InputRequest::assign(
            "Assign 4 damage and 4 horror",
            options,
            HarmAmount::new(4, 4),
        )
        .answered_by(Responder::Investigator(ROLAND)),
    );
    let board = common::mount_game(state, outcome).await;
    let slots = common::all(&board.root, ".dock .in-play .card-slot");
    let (exhausted, ready) = (&slots[0], &slots[1]);
    for slot in &slots {
        for kind in ["damage", "horror"] {
            press(&plus(slot, kind)).await;
        }
    }

    let rect = |el: &Element| el.get_bounding_client_rect();
    for kind in ["damage", "horror"] {
        let at = rect(&harm_tokens::token(exhausted, kind));
        assert!(rect(&minus(exhausted, kind)).right() <= at.left(), "{kind}");
        assert!(rect(&plus(exhausted, kind)).left() >= at.right(), "{kind}");
        assert!(rect(&minus(exhausted, kind)).left() < rect(exhausted).left());

        let at = rect(&harm_tokens::token(ready, kind));
        assert!(rect(&plus(ready, kind)).bottom() <= at.top(), "{kind}");
        assert!(rect(&minus(ready, kind)).top() >= at.bottom(), "{kind}");
        assert!(rect(&minus(ready, kind)).bottom() > rect(ready).bottom() + 5.0);
        for (name, slot) in [("exhausted", exhausted), ("ready", ready)] {
            assert_clickable(&plus(slot, kind), &format!("the {name} cop's + {kind}"));
            assert_clickable(&minus(slot, kind), &format!("the {name} cop's − {kind}"));
        }
    }

    // Past the box's left edge and its bottom one.
    let (out_left, out_below) = common::alone_on_the_page(ready, || {
        let zone = common::rect(&board.root, ".dock .in-play.zone");
        let row = common::rect(&board.root, ".dock .in-play .card-row");
        (
            zone.left() - rect(&minus(exhausted, "damage")).left(),
            row.bottom() - zone.bottom(),
        )
    });
    assert!(out_left > 5.0, "{out_left} px past the left edge");
    let button = rect(&minus(ready, "damage")).height();
    assert!(
        out_below > button * 0.5,
        "{out_below} px below the bottom edge"
    );
}

/// Thirty cards are more than fit: the last one's + is reached by scrolling
/// the row, with the prompt up as without it.
#[wasm_bindgen_test]
async fn a_box_holding_more_cards_than_fit_scrolls_to_all_of_them() {
    common::inject_style();
    let mut cards = vec![SPECIAL; 29];
    cards.push(BEAT_COP);
    let state = game((0, 0), cards);
    let outcome = attack(
        &state,
        ROLAND,
        HarmAmount::new(1, 1),
        &[(BEAT_COP, HarmAmount::new(2, 2))],
    );

    let overflows = |board: &BoardHandle| {
        let row = common::one(&board.root, ".dock .in-play .card-row");
        common::alone_on_the_page(&row, || row.scroll_height() > row.client_height())
    };
    let calm = common::mount_game(state.clone(), EngineOutcome::Done).await;
    assert!(overflows(&calm));
    let asked = common::mount_game(state, outcome).await;
    assert!(overflows(&asked));
    let cop = harm_tokens::slot(&asked, "Beat Cop");
    assert_clickable(&plus(&cop, "damage"), "the last card's +");
    press(&plus(&cop, "damage")).await;
    assert_clickable(&minus(&cop, "damage"), "the last card's −");
}

/// Two cards side by side whose images failed: each has its tokens below its
/// text, with the buttons either side, none over another card's.
#[wasm_bindgen_test]
async fn a_card_whose_image_failed_can_be_assigned_to() {
    common::inject_style();
    let state = game((0, 0), [BEAT_COP, "01021"]);
    let offered = [
        (BEAT_COP, HarmAmount::new(2, 2)),
        ("01021", HarmAmount::new(3, 1)),
    ];
    let outcome = attack(&state, ROLAND, HarmAmount::new(2, 2), &offered);
    let mut board = common::mount_game(state, outcome).await;
    let slots = [
        harm_tokens::slot(&board, "Beat Cop"),
        harm_tokens::slot(&board, "Guard Dog"),
    ];
    let mut buttons = Vec::new();
    for slot in &slots {
        common::fail_image(&common::one(slot, "img")).await;
        for kind in ["damage", "horror"] {
            press(&plus(slot, kind)).await;
            let at = harm_tokens::token(slot, kind).get_bounding_client_rect();
            assert!(at.top() >= common::rect(slot, ".tile").bottom());
            for button in [minus(slot, kind), plus(slot, kind)] {
                assert_clickable(&button, &format!("{kind} {}", button.class_name()));
                buttons.push(button.get_bounding_client_rect());
            }
            let count = buttons.len();
            assert!(buttons[count - 2].right() <= at.left(), "− to the left");
            assert!(buttons[count - 1].left() >= at.right(), "+ to the right");
        }
    }
    for (i, one) in buttons.iter().enumerate() {
        for other in &buttons[i + 1..] {
            let apart = one.right() <= other.left()
                || other.right() <= one.left()
                || one.bottom() <= other.top()
                || other.bottom() <= one.top();
            assert!(apart, "two buttons overlap");
        }
    }
    assert_eq!(
        common::texts_in(&slots[0], ".tile .chip--live"),
        ["dmg 0/2", "hor 0/2"],
        "the text counts what is placed"
    );
    press(&confirm(&board)).await;
    assert_eq!(
        common::submitted(&mut board),
        test_support::assign_by_id(&[(0, 1, 1), (1, 1, 1)])
    );
}

/// Over the card the large image opens, with the totals the card shows; over a
/// button it is closed, and over a token the token's own popover is open
/// instead.
#[wasm_bindgen_test]
async fn the_large_image_counts_the_layout_and_closes_over_the_buttons() {
    let board = beside_beat_cop().await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    press(&plus(&cop, "damage")).await;

    let damage = harm_tokens::token(&cop, "damage");
    assert_eq!(common::hit_at_centre(&damage).as_ref(), Some(&damage));
    let buttons = [
        plus(&cop, "damage"),
        minus(&cop, "damage"),
        plus(&cop, "horror"),
    ];
    common::hover(&cop).await;
    let large = common::one(&cop, ".popover");
    harm_tokens::assert_token(&large, "damage", "1", "0 damage placed, 1 assigned", true);
    assert!(common::absent(&large, ".corner-badge--horror"), "no 0");
    assert!(common::absent(&large, "button"));
    let horror = harm_tokens::token(&cop, "horror");
    let cases = buttons
        .map(|button| (Element::from(button), None))
        .into_iter()
        .chain([
            (damage, Some("0 damage placed, 1 assigned")),
            (horror, Some("0 horror")),
        ]);
    for (over, text) in cases {
        common::move_over(&cop).await;
        assert_eq!(common::count(&cop, ".popover .card-image--hover"), 1);
        let stepper = over.closest(".stepper").expect("closest").expect("one");
        common::hover(&stepper).await;
        common::move_over(&over).await;
        assert_eq!(common::popover_text(&cop).as_deref(), text);
        assert_eq!(common::count(&cop, ".popover"), u32::from(text.is_some()));
        common::unhover(&over).await;
    }
    common::unhover(&cop).await;
}

/// No offered card glows, shows a hand or opens a menu, so a click on one
/// answers nothing.
#[wasm_bindgen_test]
async fn the_options_open_no_menus_and_light_nothing() {
    let mut board = beside_beat_cop().await;
    for sel in [".menu-hit", ".card-slot.actionable", ".inv-tab.actionable"] {
        assert!(common::absent(&board.root, sel), "{sel}");
    }
    let cop = harm_tokens::slot(&board, "Beat Cop");
    assert_ne!(common::computed(&cop, "cursor"), "pointer");
    common::click(&common::one(&cop, "img"));
    task::tick().await;
    assert!(common::absent(&board.root, ".context-menu"));
    assert!(board.rx.try_recv().is_err(), "nothing sent");
}

/// The frame that answers the prompt at log position 0 and leaves `outcome`
/// live at position 1, over `game`. The board reads nothing of the answer it
/// logs.
fn next_prompt(game: GameState, outcome: EngineOutcome) -> ServerMessage {
    ServerMessage::Applied(Applied {
        answered: LogPosition(0),
        by: ROLAND,
        response: LoggedResponse::Confirm,
        what: Answered::Confirm,
        prompt: LogPosition(1),
        state: Box::new(game),
        events: Vec::new(),
        outcome,
    })
}

#[wasm_bindgen_test]
async fn a_refused_answer_keeps_the_layout_and_the_next_prompt_starts_empty() {
    common::inject_style();
    let state = game((0, 0), [BEAT_COP]);
    let asked = || {
        attack(
            &state,
            ROLAND,
            HarmAmount::new(1, 0),
            &[(BEAT_COP, HarmAmount::new(2, 0))],
        )
    };
    let mut board = common::mount_game(state.clone(), asked()).await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    press(&plus(&cop, "damage")).await;
    press(&confirm(&board)).await;
    assert_eq!(
        common::submitted(&mut board),
        test_support::assign_by_id(&[(0, 1, 0)])
    );
    harm_tokens::assert_token(&cop, "damage", "1", "0 damage placed, 1 assigned", true);

    common::arrives(
        &board,
        ServerMessage::Rejected(Refusal::Engine("no".to_string())),
    )
    .await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    harm_tokens::assert_token(&cop, "damage", "1", "0 damage placed, 1 assigned", true);
    press(&confirm(&board)).await;
    assert_eq!(
        common::submitted(&mut board),
        test_support::assign_by_id(&[(0, 1, 0)])
    );

    // A second, identical attack.
    common::arrives(&board, next_prompt(state.clone(), asked())).await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    harm_tokens::assert_token(&cop, "damage", "0", "0 damage", false);
    assert_eq!(left(&board), ["1 damage"]);
    assert!(confirm(&board).disabled());
}

/// Tal holds Roland and Agnes, and each has a Beat Cop. Agnes is asked first:
/// only her tab has buttons, and her layout survives a look at Roland's. Then
/// Roland is asked, on his.
#[wasm_bindgen_test]
async fn each_of_two_investigators_you_hold_is_assigned_on_their_own_tab() {
    common::inject_style();
    let state = game((0, 0), [BEAT_COP]);
    let asked = |who| {
        attack(
            &state,
            who,
            HarmAmount::new(1, 1),
            &[(BEAT_COP, HarmAmount::new(2, 2))],
        )
    };
    let mut board = tabs::mount_table_at(YOU, state.clone(), asked(AGNES)).await;
    assert_eq!(tabs::docked(&board), "Agnes Baker");
    press(&plus(&harm_tokens::slot(&board, "Beat Cop"), "damage")).await;

    common::click_tab(&board.root, "Roland Banks").await;
    assert!(common::absent(&board.root, ".stepper, .prompt-strip"));
    assert!(common::absent(&board.root, ".dock .corner-badge"));
    assert_eq!(
        lobby::texts(&board, ".inv-tab.needs-you .tab-name"),
        ["Agnes Baker"]
    );
    assert!(common::absent(&board.root, ".inv-tab.actionable"));

    common::click_tab(&board.root, "Agnes Baker").await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    harm_tokens::assert_token(&cop, "damage", "1", "0 damage placed, 1 assigned", true);
    press(&plus(&harm_tokens::investigator_slot(&board), "horror")).await;
    press(&confirm(&board)).await;
    assert_eq!(
        common::submitted(&mut board),
        test_support::assign_by_id(&[(0, 1, 0), (1, 0, 1)])
    );

    common::arrives(&board, next_prompt(state.clone(), asked(ROLAND))).await;
    assert_eq!(tabs::docked(&board), "Roland Banks");
    assert_eq!(left(&board), ["1 damage", "1 horror"]);
    assert!(!plus(&harm_tokens::slot(&board, "Beat Cop"), "damage").disabled());
}

/// Each press of a fast pair counts, on + and on −, and a fast second click on
/// Confirm, which sends, still doesn't.
#[wasm_bindgen_test]
async fn a_fast_second_press_counts_on_the_buttons_and_not_on_confirm() {
    common::inject_style();
    let state = game((0, 0), [BEAT_COP]);
    let outcome = attack(
        &state,
        ROLAND,
        HarmAmount::new(2, 0),
        &[(BEAT_COP, HarmAmount::new(2, 0))],
    );
    let mut board = common::mount_game(state, outcome).await;
    let roland = harm_tokens::investigator_slot(&board);
    for (button, count) in [
        (plus(&roland, "damage"), "2"),
        (minus(&roland, "damage"), "0"),
    ] {
        for press in [1, 2] {
            double_click::click_counted(&button, press).await;
        }
        assert_eq!(
            harm_tokens::token(&roland, "damage")
                .text_content()
                .as_deref(),
            Some(count)
        );
    }
    for press in [1, 2] {
        double_click::click_counted(&plus(&roland, "damage"), press).await;
    }
    double_click::click_counted(&confirm(&board), 2).await;
    assert!(board.rx.try_recv().is_err(), "Confirm is guarded");
}

/// A press rebuilds no button, so the one pressed keeps the keyboard's focus.
#[wasm_bindgen_test]
async fn the_buttons_are_named_and_keep_the_focus() {
    let warnings = WarnCapture::start();
    let board = beside_beat_cop().await;
    let cop = harm_tokens::slot(&board, "Beat Cop");
    let button = plus(&cop, "horror");
    for (button, name) in [
        (&button, "Assign 1 horror to Beat Cop"),
        (&minus(&cop, "horror"), "Take 1 horror back"),
    ] {
        assert_eq!(button.get_attribute("title").as_deref(), Some(name));
        assert_eq!(button.get_attribute("aria-label").as_deref(), Some(name));
    }
    button.focus().expect("focus");
    press(&button).await;
    let focused = document().active_element();
    assert_eq!(focused.as_ref(), Some(button.as_ref()));
    press(&minus(&cop, "horror")).await;
    assert_eq!(warnings.untracked_reads(), Vec::<String>::new());
}
