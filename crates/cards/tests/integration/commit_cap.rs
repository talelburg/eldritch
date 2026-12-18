//! Integration: the "Max N committed per skill test" cap is enforced at the
//! commit window, against the real `cards::REGISTRY`.
//!
//! Guts 01089 prints *"Max 1 committed per skill test."*, so a hand holding
//! two copies is offered one at the window; committing one is fine.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use cards::impls::{fearless, guts};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::state::{ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, SkillKind};
use game_core::test_support::{seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);

/// Investigator's turn, holding `copies` copies of Guts, with a deterministic
/// chaos bag, paused at the commit window of a difficulty-1 Willpower test.
fn at_commit_window(copies: usize) -> TestSession {
    at_commit_window_holding(&vec![guts::CODE; copies])
}

/// [`at_commit_window`], holding `hand`.
fn at_commit_window_holding(hand: &[CardCode]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        // A card for Guts' success draw to land on. Without it the draw hits
        // an empty deck, which applies the deck-out horror —
        // irrelevant noise for a test about the commit cap.
        .with_seat(seat(1).hand(hand.iter().cloned()).deck(["spare-1"]))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, 1)
}

/// The card at `hand_index` in the investigator's hand, as an option anchor.
fn hand_card(hand_index: u8) -> OptionTarget {
    OptionTarget::HandCard {
        investigator: INV,
        hand_index,
    }
}

/// Two copies of Guts in hand offer one: the cap is a maximum across every
/// copy of the title, and copies are identical, so the window offers only as
/// many as may still be committed rather than rejecting a pick of both.
#[test]
fn two_guts_in_hand_offers_one() {
    let session = at_commit_window(2);
    assert_eq!(
        session.offered_at(&hand_card(0)) + session.offered_at(&hand_card(1)),
        1,
        "one of the two Guts is offered",
    );
}

/// A title with no commit limit offers every copy. Fearless 01067 prints
/// *"If this skill test is successful, heal 1 horror."* and no maximum.
#[test]
fn a_title_with_no_commit_limit_offers_every_copy() {
    let session = at_commit_window_holding(&[fearless::CODE, fearless::CODE]);
    assert_eq!(session.offered_at(&hand_card(0)), 1, "first Fearless");
    assert_eq!(session.offered_at(&hand_card(1)), 1, "second Fearless");
}

/// Committing a single copy is within the cap and resolves normally.
#[test]
fn committing_at_the_cap_is_allowed() {
    let session = at_commit_window(1).commit(&[guts::CODE]);
    session.assert_at_turn_menu(INV);
    assert!(!session.state().has_skill_test_in_flight());
    assert!(
        session.state().investigators[&INV]
            .discard
            .contains(&guts::CODE),
        "the committed Guts resolved and was discarded",
    );
}
