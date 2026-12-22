//! Lucky! 01084, the upgraded one, end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01084):
//!
//! > Fast. Play when you would fail a skill test.
//! > Get +2 to your skill value for that test. Draw 1 card.
//!
//! Rulings (<https://arkhamdb.com/card/01084>):
//!
//! > The "When you would fail a skill test" triggering condition comes before
//! > the "After you fail a skill test" triggering condition, so you cannot play
//! > Lucky! after you use Rabbit’s Foot or play "Look what I found!".
//!
//! > If you reveal an Auto-Fail token, your total skill value is considered to
//! > be 0, all modifiers are ignored.
//!
//! A drawn Lucky! joins the open window, as Rabbit's Foot 01075's ruling has it
//! (<https://arkhamdb.com/card/01075>): *"If you use this to draw a card with
//! the same triggering condition (e.g. "Look what I found!"), you can play that
//! card during the same reaction window."*

use card_dsl::card_data::CardCode;
use cards::impls::{leather_coat, lucky, lucky_2, rabbits_foot};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, TestSession};
use game_core::{assert_event, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// Investigator 1, at 3 in every skill with 5 resources and Lucky! 01084 in
/// hand over a deck of `top` and Leather Coat, tests willpower against
/// `difficulty`, revealing `token`, and would fail.
fn would_fail(difficulty: i8, token: ChaosToken, top: CardCode) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .actions(3)
                .resources(5)
                .hand([lucky_2::CODE])
                .deck([top, leather_coat::CODE]),
        )
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, difficulty)
        .commit(&[]);
    assert_eq!(session.offered_at(&in_hand(lucky_2::CODE)), 1);
    session
}

fn in_hand(code: CardCode) -> OptionTarget {
    OptionTarget::HandCardByCode {
        investigator: INV,
        code,
    }
}

fn hand(session: &TestSession) -> &[CardCode] {
    &session.state().investigators[&INV].hand
}

#[test]
fn it_turns_a_failure_into_a_success_and_draws_a_card() {
    // 3 against 4 fails by 1; +2 makes it a success by 1.
    let session =
        would_fail(4, ChaosToken::Numeric(0), leather_coat::CODE).pick(in_hand(lucky_2::CODE));

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::SkillTestSucceeded { margin: 1, .. }
    );
    assert_no_event!(session.events(), Event::SkillTestFailed { .. });
    let inv = &session.state().investigators[&INV];
    assert_eq!(inv.hand, [leather_coat::CODE]);
    assert_eq!(inv.deck.len(), 1, "one card drawn");
    assert_eq!(inv.resources, 4, "it costs 1");
    assert_eq!(inv.actions_remaining, 3, "it is Fast");
    assert_eq!(inv.discard, [lucky_2::CODE]);
}

#[test]
fn it_draws_a_card_when_the_test_still_fails() {
    // 3 against 6 fails by 3; +2 leaves it failing by 1.
    let session =
        would_fail(6, ChaosToken::Numeric(0), leather_coat::CODE).pick(in_hand(lucky_2::CODE));

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestFailed { by: 1, .. });
    assert_eq!(hand(&session), [leather_coat::CODE]);
}

/// After an automatic failure the +2 is ignored, and the card is still drawn.
#[test]
fn it_draws_a_card_after_an_automatic_failure() {
    let session =
        would_fail(2, ChaosToken::AutoFail, leather_coat::CODE).pick(in_hand(lucky_2::CODE));

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::SkillTestFailed { by: 2, .. });
    assert_eq!(hand(&session), [leather_coat::CODE]);
}

/// Either version, drawn while the test still fails, is offered in the same
/// window and can turn the test into a success.
#[test]
fn a_drawn_lucky_is_offered_in_the_same_window_while_the_test_still_fails() {
    for drawn in [lucky::CODE, lucky_2::CODE] {
        let session =
            would_fail(6, ChaosToken::Numeric(0), drawn.clone()).pick(in_hand(lucky_2::CODE));
        assert_eq!(session.offered_at(&in_hand(drawn.clone())), 1, "{drawn}");

        let session = session.pick(in_hand(drawn));
        session.assert_at_turn_menu(INV);
        assert_event!(
            session.events(),
            Event::SkillTestSucceeded { margin: 1, .. }
        );
        assert_eq!(session.state().investigators[&INV].resources, 3);
    }
}

#[test]
fn a_drawn_lucky_is_not_offered_once_the_test_succeeds() {
    for drawn in [lucky::CODE, lucky_2::CODE] {
        let session =
            would_fail(4, ChaosToken::Numeric(0), drawn.clone()).pick(in_hand(lucky_2::CODE));

        session.assert_at_turn_menu(INV);
        assert_event!(
            session.events(),
            Event::SkillTestSucceeded { margin: 1, .. }
        );
        assert_eq!(hand(&session), [drawn], "drawn, and kept");
    }
}

/// The first ruling: once the test has failed, *"when you would fail"* has
/// passed. Rabbit's Foot 01075 (*"After you fail a skill test, exhaust Rabbit's
/// Foot: Draw 1 card."*) draws it too late.
#[test]
fn drawn_after_the_failure_it_is_not_offered() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(
            seat(1)
                .at(HERE)
                .resources(5)
                .in_play([rabbits_foot::CODE])
                .deck([lucky_2::CODE]),
        )
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, 4)
        .commit(&[]);
    let foot = session.state().card(INV, rabbits_foot::CODE);

    let session = session.pick(foot);
    session.assert_at_turn_menu(INV);
    assert_eq!(hand(&session), [lucky_2::CODE]);
}
