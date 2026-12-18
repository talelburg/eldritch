//! Opportunist 01053: a skill returned to hand when the test succeeds by 3 or
//! more.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01053):
//! > Commit only to a skill test you are performing.
//! > If you succeed by 3 or more, return Opportunist to your hand after this
//! > test instead of discarding it.
//!
//! 1 wild icon. No rulings (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! The commit restriction is checked against the committing investigator; its
//! tests, which need a second investigator at the performer's location, are in
//! `helper_commits.rs`.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use cards::impls::{opportunist, unexpected_courage};
use cards::TEST_REGISTRIES;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, DiscardPile, GameStateBuilder, InvestigatorId, SkillKind, Zone,
};
use game_core::test_support::{seat, TestSession};
use game_core::{assert_event, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);

/// A difficulty-2 Willpower test, drawing a `Numeric(0)` token, with `hand`
/// committed by an investigator of `willpower`: Opportunist's wild icon makes
/// the margin `willpower + 1 - 2` before any other committed card.
fn commit_to_willpower_test(willpower: i8, hand: &[CardCode]) -> TestSession {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .skill(SkillKind::Willpower, willpower)
                .hand(hand.iter().cloned()),
        )
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .test_skill(INV, SkillKind::Willpower, 2)
        .commit(hand);
    session.assert_at_turn_menu(INV);
    session
}

fn in_hand(session: &TestSession, code: &CardCode) -> bool {
    session.state().investigators[&INV]
        .hand
        .contains(&code.clone())
}

fn in_discard(session: &TestSession, code: &CardCode) -> bool {
    session.state().investigators[&INV]
        .discard
        .contains(&code.clone())
}

#[test]
fn succeeding_by_exactly_3_returns_opportunist_to_hand() {
    // Willpower 4 + 1 wild vs 2: succeeds by 3.
    let session = commit_to_willpower_test(4, &[opportunist::CODE]);
    assert!(
        in_hand(&session, &opportunist::CODE),
        "Opportunist is back in hand"
    );
    assert!(
        !in_discard(&session, &opportunist::CODE),
        "and not discarded"
    );
    assert_event!(
        session.events(),
        Event::CommittedCardReturnedToHand { investigator: INV, code } if *code == opportunist::CODE
    );
    assert_no_event!(
        session.events(),
        Event::CardDiscarded { code, .. } if *code == opportunist::CODE
    );
}

#[test]
fn succeeding_by_exactly_2_discards_opportunist() {
    // Willpower 3 + 1 wild vs 2: succeeds by 2.
    let session = commit_to_willpower_test(3, &[opportunist::CODE]);
    assert!(!in_hand(&session, &opportunist::CODE));
    assert!(
        in_discard(&session, &opportunist::CODE),
        "Opportunist is discarded"
    );
    assert_event!(
        session.events(),
        Event::CardDiscarded {
            code,
            from: Zone::Hand,
            to: DiscardPile::Investigator(INV),
        } if *code == opportunist::CODE
    );
    assert_no_event!(session.events(), Event::CommittedCardReturnedToHand { .. });
}

#[test]
fn failing_discards_opportunist() {
    // Willpower 0 + 1 wild vs 2: fails by 1.
    let session = commit_to_willpower_test(0, &[opportunist::CODE]);
    assert!(!in_hand(&session, &opportunist::CODE));
    assert!(
        in_discard(&session, &opportunist::CODE),
        "Opportunist is discarded"
    );
    assert_no_event!(session.events(), Event::CommittedCardReturnedToHand { .. });
}

/// The margin counts every committed card, and only Opportunist goes back:
/// Unexpected Courage, committed beside it, is discarded as usual.
#[test]
fn only_opportunist_returns_when_committed_with_another_card() {
    // Willpower 2 + 1 wild + 2 wild vs 2: succeeds by 3.
    let session = commit_to_willpower_test(2, &[opportunist::CODE, unexpected_courage::CODE]);
    assert!(
        in_hand(&session, &opportunist::CODE),
        "Opportunist is back in hand"
    );
    assert!(
        in_discard(&session, &unexpected_courage::CODE),
        "Unexpected Courage is discarded",
    );
    assert!(!in_hand(&session, &unexpected_courage::CODE));
}
