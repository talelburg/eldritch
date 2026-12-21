//! End-to-end tests for Rabbit's Foot (01075).
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core.json`):
//! *"\[reaction\] After you fail a skill test, exhaust Rabbit's Foot: Draw 1
//! card."*
//!
//! Ruling (<https://arkhamdb.com/card/01075>):
//!
//! > If you use this to draw a card with the same triggering condition (e.g.
//! > "Look what I found!"), you can play that card during the same reaction
//! > window.

use cards::impls::{leather_coat, look_what_i_found, rabbits_foot};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::OptionTarget;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// Investigator 1 with Rabbit's Foot in play and two cards in their deck,
/// investigator 2 beside them, at investigator 1's open turn. Every skill is
/// the stock 3 and the bag is a lone `Numeric(0)`.
fn board() -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .deck([leather_coat::CODE, leather_coat::CODE])
                .in_play([rabbits_foot::CODE]),
        )
        .with_seat(seat(2))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
}

fn foot(session: &TestSession) -> OptionTarget {
    session.state().card(INV, rabbits_foot::CODE)
}

fn foot_exhausted(session: &TestSession) -> bool {
    let id = session.state().in_play(INV, rabbits_foot::CODE);
    session.state().investigators[&INV]
        .cards_in_play
        .iter()
        .any(|c| c.instance_id == id && c.exhausted)
}

/// `investigator` runs a willpower test at `difficulty`, committing nothing.
fn test(session: TestSession, investigator: InvestigatorId, difficulty: i8) -> TestSession {
    session
        .test_skill(investigator, SkillKind::Willpower, difficulty)
        .commit(&[])
}

#[test]
fn after_you_fail_a_test_exhausting_the_foot_draws_a_card() {
    let session = board();
    let foot = foot(&session);

    // 3 vs 4 fails, and the after-window offers the foot.
    let session = test(session, INV, 4);
    assert_eq!(session.offered_at(&foot), 1, "got {:?}", session.prompt());

    let session = session.pick(foot);
    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![leather_coat::CODE],
        "drew the top card",
    );
    assert!(foot_exhausted(&session), "exhausting it is the cost");
}

#[test]
fn the_reaction_may_be_declined() {
    let session = board();

    let session = test(session, INV, 4).skip();

    session.assert_at_turn_menu(INV);
    assert!(session.state().investigators[&INV].hand.is_empty());
    assert!(!foot_exhausted(&session));
}

/// Used once, the foot is exhausted, so a second failure offers nothing.
#[test]
fn an_exhausted_foot_is_not_offered() {
    let session = board();
    let foot = foot(&session);
    let session = test(session, INV, 4).pick(foot);

    let session = test(session, INV, 4);

    session.assert_at_turn_menu(INV);
    assert_eq!(
        session.state().investigators[&INV].hand,
        vec![leather_coat::CODE],
        "only the first draw",
    );
}

#[test]
fn a_successful_test_does_not_offer_the_foot() {
    let session = test(board(), INV, 3);

    session.assert_at_turn_menu(INV);
    assert!(session.state().investigators[&INV].hand.is_empty());
}

/// *"After you fail"*: another investigator's failure is not the
/// controller's.
#[test]
fn another_investigators_failure_does_not_offer_the_foot() {
    let session = board();
    let foot = foot(&session);

    let session = test(session, OTHER, 4);

    assert_eq!(session.offered_at(&foot), 0, "got {:?}", session.prompt());
    assert!(session.state().investigators[&INV].hand.is_empty());
}

// --- A drawn card with the same triggering condition ----------------------

/// Investigator 1, as `investigator` completes them, fails to investigate a
/// shroud-4 location holding 4 clues with intellect `intellect`, Rabbit's Foot
/// in play and "Look what I found!" 01079 on top of the deck.
fn failed_investigation(intellect: i8, investigator: impl FnOnce(Seat) -> Seat) -> TestSession {
    let shaped = investigator(
        seat(1)
            .at(HERE)
            .skill(SkillKind::Intellect, intellect)
            .resources(5)
            .deck([look_what_i_found::CODE, leather_coat::CODE]),
    );
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(shaped.in_play([rabbits_foot::CODE]))
        .with_location(location(HERE).shroud(4).clues(4))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
        .take(&TurnAction::Investigate { investigator: INV })
        .commit(&[])
}

/// The anchor of the "Look what I found!" copies in investigator 1's hand.
fn found_in_hand() -> OptionTarget {
    OptionTarget::HandCardByCode {
        investigator: INV,
        code: look_what_i_found::CODE,
    }
}

/// Regression for #1082: the foot is the window's only option, and the window
/// stays open for the card it drew.
#[test]
fn a_drawn_look_what_i_found_is_playable_in_the_same_window() {
    // Intellect 2 against shroud 4: failed by 2.
    let window = failed_investigation(2, |inv| inv);
    let foot = foot(&window);
    assert_eq!(window.prompt().options.len(), 1, "{:?}", window.prompt());

    let drawn = window.pick(foot);
    assert_eq!(
        drawn.offered_at(&found_in_hand()),
        1,
        "{:?}",
        drawn.prompt()
    );

    let done = drawn.pick(found_in_hand());
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(inv.clues, 2, "discovered 2 clues");
    assert_eq!(done.state().locations[&HERE].clues, 2);
    assert_eq!(inv.resources, 3, "its cost of 2 was paid");
    assert_eq!(inv.discard, vec![look_what_i_found::CODE]);
}

/// Failed by 3, the drawn event's own condition (*"by 2 or less"*) isn't met,
/// so the window closes on the draw.
#[test]
fn a_drawn_look_what_i_found_is_not_offered_after_failing_by_three() {
    // Intellect 1 against shroud 4.
    let window = failed_investigation(1, |inv| inv);
    let foot = foot(&window);

    let done = window.pick(foot);

    done.assert_at_turn_menu(INV);
    assert_eq!(
        done.state().investigators[&INV].hand,
        vec![look_what_i_found::CODE],
        "drawn, and not playable",
    );
    assert_eq!(done.state().locations[&HERE].clues, 4);
}

/// Its cost of 2 is checked when the drawn card would be offered.
#[test]
fn a_drawn_look_what_i_found_is_not_offered_without_the_resources() {
    let window = failed_investigation(2, |inv| inv.resources(1));
    let foot = foot(&window);

    let done = window.pick(foot);

    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(inv.hand, vec![look_what_i_found::CODE]);
    assert_eq!(inv.resources, 1);
}

/// Each copy answers the failure once, so the drawn one joins the one already
/// offered and both are played.
#[test]
fn a_copy_in_hand_and_a_drawn_one_are_both_playable() {
    let window = failed_investigation(2, |inv| inv.hand([look_what_i_found::CODE]));
    let foot = foot(&window);

    let first = window.pick(foot).pick(found_in_hand());
    assert_eq!(
        first.offered_at(&found_in_hand()),
        1,
        "{:?}",
        first.prompt()
    );

    let done = first.pick(found_in_hand());
    done.assert_at_turn_menu(INV);
    let inv = &done.state().investigators[&INV];
    assert_eq!(inv.clues, 4, "2 clues each");
    assert_eq!(inv.resources, 1, "5 less two costs of 2");
    assert!(inv.hand.is_empty());
}
