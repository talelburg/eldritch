//! The neutral cards' effect shapes end-to-end
//! against the real `cards::REGISTRY`.
//!
//! - Emergency Cache 01088: `on_play(gain_resources(You, 3))`.
//! - Guts 01089 and Manual Dexterity 01092: *"If this test is successful, draw
//!   1 card."* — each draws on a successful committed-to test, not on a failed
//!   one.
//!
//! Perception 01090 and Overpower 01091 print the same text. `helper_commits`
//! plays all four committed to another investigator's test.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{PlaySource, TurnAction};
use game_core::event::Event;
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, SkillKind,
};
use game_core::test_support::{seat, Seat, TestSession};
use game_core::{assert_event, assert_no_event};

const EMERGENCY_CACHE: &str = "01088";
const GUTS: &str = "01089";
const MANUAL_DEXTERITY: &str = "01092";
const INV: InvestigatorId = InvestigatorId(1);

#[test]
fn emergency_cache_play_gains_three_resources() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).hand([EMERGENCY_CACHE]))
        .open_turn(INV)
        .session();
    let before = session.state().investigators[&INV].resources;

    let session = session.take(&TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    });

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::ResourcesGained { amount: 3, .. });
    assert_eq!(session.state().investigators[&INV].resources, before + 3);
}

/// Investigator 1 holding the skill card `code` + spare deck cards.
fn holding(code: &str) -> Seat {
    seat(1).hand([code]).deck(["spare-1", "spare-2"])
}

/// `investigator`'s turn with a chaos bag of `token` (`Numeric(0)` → success
/// vs difficulty 1; `AutoFail` → failure).
fn board(investigator: Seat, token: ChaosToken) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(investigator)
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(INV)
        .session()
}

/// A willpower (1) test, committing Guts to it.
fn perform_and_commit_guts(session: TestSession) -> TestSession {
    session
        .test_skill(INV, SkillKind::Willpower, 1)
        .commit(&[GUTS])
}

#[test]
fn guts_draws_a_card_on_a_successful_test() {
    // willpower 3 + Numeric(0) vs difficulty 1 → success → draw 1.
    let s = perform_and_commit_guts(board(holding(GUTS), ChaosToken::Numeric(0)));
    s.assert_at_turn_menu(INV);
    assert_event!(s.finish().events, Event::CardsDrawn { count: 1, .. });
}

#[test]
fn guts_draws_nothing_on_a_failed_test() {
    // AutoFail → failure → no draw.
    let s = perform_and_commit_guts(board(holding(GUTS), ChaosToken::AutoFail));
    s.assert_at_turn_menu(INV);
    assert_no_event!(s.finish().events, Event::CardsDrawn { .. });
}

/// An agility (1) test, committing Manual Dexterity to it.
fn perform_and_commit_manual_dexterity(token: ChaosToken) -> TestSession {
    let session = board(holding(MANUAL_DEXTERITY), token)
        .test_skill(INV, SkillKind::Agility, 1)
        .commit(&[MANUAL_DEXTERITY]);
    session.assert_at_turn_menu(INV);
    session
}

#[test]
fn manual_dexterity_draws_a_card_on_a_successful_test() {
    // agility 3 + 2 icons + Numeric(0) vs difficulty 1 → success → draw 1.
    let session = perform_and_commit_manual_dexterity(ChaosToken::Numeric(0));
    assert_event!(session.events(), Event::CardsDrawn { count: 1, .. });
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![CardCode::new("spare-1")]
    );
}

#[test]
fn manual_dexterity_draws_nothing_on_a_failed_test() {
    // AutoFail → failure → no draw.
    let session = perform_and_commit_manual_dexterity(ChaosToken::AutoFail);
    assert_no_event!(session.events(), Event::CardsDrawn { .. });
    assert!(session.state().investigators[&INV].hand.is_empty());
}

/// Regression for #636: a card-effect draw obeys the empty-deck rule like the
/// Draw action does. Rules Reference, glossary "Drawing Cards": "If an investigator
/// with an empty investigator deck needs to draw a card, that investigator
/// shuffles his or her discard pile back into his or her deck, then draws
/// the card, and upon completion of the entire draw takes one horror."
#[test]
fn guts_on_an_empty_deck_reshuffles_the_discard_and_takes_one_horror() {
    let empty_deck = seat(1).hand([GUTS]).discard(["spare-1", "spare-2"]);

    let s = perform_and_commit_guts(board(empty_deck, ChaosToken::Numeric(0)));

    s.assert_at_turn_menu(INV);
    let r = s.finish();
    assert_event!(r.events, Event::DeckShuffled { .. });
    assert_event!(r.events, Event::CardsDrawn { count: 1, .. });
    assert_event!(
        r.events,
        Event::HorrorPlacedOnInvestigator { amount: 1, .. }
    );
    let inv = &r.state.investigators[&INV];
    assert_eq!(
        inv.discard,
        vec![CardCode::new(GUTS)],
        "the two discarded cards shuffled back into the deck; only the \
         just-resolved Guts remains in the discard",
    );
    assert_eq!(inv.deck.len(), 1, "two cards returned, one of them drawn");
    assert_eq!(inv.horror(), 1, "deck-out costs 1 horror, once");
}
