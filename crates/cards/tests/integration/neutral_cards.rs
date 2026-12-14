//! The neutral cards' effect shapes end-to-end
//! against the real `cards::REGISTRY`.
//!
//! - Emergency Cache 01088: `on_play(gain_resources(You, 3))`.
//! - Guts 01089, Overpower 01091 and Manual Dexterity 01092: *"If this test is
//!   successful, draw 1 card."* — each draws on a successful committed-to test,
//!   not on a failed one.
//!
//! Perception 01090 prints the same text. `helper_commits` plays all four
//! committed to another investigator's test.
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
const OVERPOWER: &str = "01091";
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

/// A `skill` (1) test, committing `code` to it, back at the turn menu.
fn perform_and_commit(session: TestSession, skill: SkillKind, code: &str) -> TestSession {
    let session = session.test_skill(INV, skill, 1).commit(&[code]);
    session.assert_at_turn_menu(INV);
    session
}

/// `code`, committed to a successful `skill` test, draws exactly 1 card.
fn assert_draws_one_on_success(skill: SkillKind, code: &str) {
    // skill 3 + 2 icons + Numeric(0) vs difficulty 1 → success → draw 1.
    let session = perform_and_commit(board(holding(code), ChaosToken::Numeric(0)), skill, code);
    assert_event!(session.events(), Event::CardsDrawn { count: 1, .. });
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![CardCode::new("spare-1")]
    );
}

/// `code`, committed to a failed `skill` test, draws nothing.
fn assert_draws_nothing_on_failure(skill: SkillKind, code: &str) {
    // AutoFail → failure → no draw.
    let session = perform_and_commit(board(holding(code), ChaosToken::AutoFail), skill, code);
    assert_no_event!(session.events(), Event::CardsDrawn { .. });
    assert!(session.state().investigators[&INV].hand.is_empty());
}

#[test]
fn guts_draws_a_card_on_a_successful_test() {
    assert_draws_one_on_success(SkillKind::Willpower, GUTS);
}

#[test]
fn guts_draws_nothing_on_a_failed_test() {
    assert_draws_nothing_on_failure(SkillKind::Willpower, GUTS);
}

#[test]
fn overpower_draws_a_card_on_a_successful_test() {
    assert_draws_one_on_success(SkillKind::Combat, OVERPOWER);
}

#[test]
fn overpower_draws_nothing_on_a_failed_test() {
    assert_draws_nothing_on_failure(SkillKind::Combat, OVERPOWER);
}

#[test]
fn manual_dexterity_draws_a_card_on_a_successful_test() {
    assert_draws_one_on_success(SkillKind::Agility, MANUAL_DEXTERITY);
}

#[test]
fn manual_dexterity_draws_nothing_on_a_failed_test() {
    assert_draws_nothing_on_failure(SkillKind::Agility, MANUAL_DEXTERITY);
}

/// Regression for #636: a card-effect draw obeys the empty-deck rule like the
/// Draw action does. Rules Reference, glossary "Drawing Cards": "If an investigator
/// with an empty investigator deck needs to draw a card, that investigator
/// shuffles his or her discard pile back into his or her deck, then draws
/// the card, and upon completion of the entire draw takes one horror."
#[test]
fn guts_on_an_empty_deck_reshuffles_the_discard_and_takes_one_horror() {
    let empty_deck = seat(1).hand([GUTS]).discard(["spare-1", "spare-2"]);

    let board = board(empty_deck, ChaosToken::Numeric(0));
    let r = perform_and_commit(board, SkillKind::Willpower, GUTS).finish();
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
