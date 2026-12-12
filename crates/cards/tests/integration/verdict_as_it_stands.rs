//! Integration: the in-flight skill test's verdict, read at the pauses of a
//! real test, before it is logged.
//!
//! `glossary/Modifiers.md`: *"The game state constantly checks and (if
//! necessary) updates the count of any variable value or quantity that is being
//! modified."* [`verdict_as_it_stands`] is that count for the test: the total
//! skill value ST.5 would work out if it ran now, and the difficulty ST.6 would
//! compare it to. The skill-test panel shows both.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{verdict_as_it_stands, OptionTarget};
use game_core::event::Event;
use game_core::state::{
    CardCode, ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};

/// Magnifying Glass 01030: *"You get +1 \[intellect\] while investigating."*
const MAGNIFYING_GLASS: &str = "01030";
/// Haunted 01098: *"You get -1 to each of your skills."*
const HAUNTED: &str = "01098";
/// Perception 01090: two intellect icons.
const PERCEPTION: &str = "01090";

/// Hyperawareness 01034: *"\[fast\] Spend 1 resource: You get +1 \[intellect\]
/// for this skill test."*
const HYPERAWARENESS: &str = "01034";
/// The printed order of Hyperawareness's intellect ability, the first of two.
const INTELLECT_ABILITY: usize = 0;
/// Lucky! 01080: *"Fast. Play when you would fail a skill test. Get +2 to your
/// skill value for that test."*
const LUCKY: &str = "01080";

/// The investigator performing the test.
const ROLAND: InvestigatorId = InvestigatorId(1);
/// A helper at Roland's location.
const DAISY: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// `roland`'s open turn at a shroud-3 location, with a lone `token` in the bag.
fn board(roland: Seat, token: ChaosToken) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(roland.at(HERE))
        .with_location(location(HERE).shroud(3).clues(1))
        .with_chaos_bag(ChaosBag::new([token]))
        .open_turn(ROLAND)
}

/// The total and the difficulty `session`'s test reads now.
fn read(session: &TestSession) -> (i8, i8) {
    previewing(session, &[])
}

/// [`read`], with `further` counted as committed.
fn previewing(session: &TestSession, further: &[&str]) -> (i8, i8) {
    let further: Vec<CardCode> = further.iter().map(|&code| CardCode::new(code)).collect();
    let verdict = verdict_as_it_stands(session.state(), TEST_REGISTRIES.cards, &further)
        .expect("a test is in flight");
    (verdict.total, verdict.difficulty)
}

const INVESTIGATE: TurnAction = TurnAction::Investigate {
    investigator: ROLAND,
};

/// Intellect 3, +1 from Magnifying Glass, which counts only while
/// investigating: a bare Intellect test against 3 reads the plain 3.
#[test]
fn magnifying_glass_counts_from_the_start_of_an_investigation_and_not_in_a_bare_test() {
    let session = || board(seat(1).in_play([MAGNIFYING_GLASS]), ChaosToken::Numeric(0)).session();

    assert_eq!(read(&session().take(&INVESTIGATE)), (4, 3));
    assert_eq!(
        read(&session().test_skill(ROLAND, SkillKind::Intellect, 3)),
        (3, 3)
    );
}

/// Daisy's two intellect icons are in Roland's total by the time he is asked
/// for his own commit.
#[test]
fn a_helpers_commit_raises_the_total_by_its_icons() {
    let session = board(seat(1), ChaosToken::Numeric(0))
        .with_seat(seat(2).at(HERE).hand([PERCEPTION]))
        .with_seating([ROLAND, DAISY])
        .session()
        .test_skill(ROLAND, SkillKind::Intellect, 3);
    assert_eq!(read(&session), (3, 3), "Daisy is still choosing");

    assert_eq!(read(&session.commit(&[PERCEPTION])), (5, 3));
}

#[test]
fn hyperawareness_raises_the_total_by_one_for_each_payment() {
    let session = board(
        seat(1).resources(2).in_play([HYPERAWARENESS]),
        ChaosToken::Numeric(0),
    )
    .session()
    .test_skill(ROLAND, SkillKind::Intellect, 3);
    let card = session.state().card(ROLAND, HYPERAWARENESS);
    assert_eq!(read(&session), (3, 3));

    let session = session.pick_nth_at(card.clone(), INTELLECT_ABILITY);
    assert_eq!(read(&session), (4, 3));
    let session = session.pick_nth_at(card, INTELLECT_ABILITY);
    assert_eq!(read(&session), (5, 3));
}

/// Roland's Intellect test against 6, driven to Lucky!'s window with `copies`
/// of it in hand and `token` revealed.
fn at_luckys_window(copies: usize, token: ChaosToken) -> TestSession {
    board(seat(1).resources(5).hand(vec![LUCKY; copies]), token)
        .session()
        .test_skill(ROLAND, SkillKind::Intellect, 6)
        .commit(&[])
}

fn lucky() -> OptionTarget {
    OptionTarget::HandCardByCode {
        investigator: ROLAND,
        code: CardCode::new(LUCKY),
    }
}

/// Intellect 3 with a -1 token is 2, and the first Lucky! makes it 4: still
/// short of 6, so a second is offered.
#[test]
fn a_resolved_token_and_then_lucky_are_in_the_total_at_luckys_window() {
    let window = at_luckys_window(2, ChaosToken::Numeric(-1));
    assert_eq!(read(&window), (2, 6));

    let window = window.pick_nth_at(lucky(), 0);
    assert_eq!(window.offered_at(&lucky()), 1, "{:?}", window.prompt());
    assert_eq!(read(&window), (4, 6));
}

/// Lucky!'s ruling (<https://arkhamdb.com/card/01080>): *"If you reveal an
/// \[auto_fail\] auto-fail token, your total skill value is considered to be 0,
/// overriding any modifiers."*
#[test]
fn an_auto_fail_token_makes_the_total_zero() {
    assert_eq!(read(&at_luckys_window(1, ChaosToken::AutoFail)), (0, 6));
}

/// Passing on Lucky! changes nothing, so the result is logged with the numbers
/// the window showed.
#[test]
fn with_nothing_changing_in_between_the_result_carries_what_was_read() {
    let window = at_luckys_window(1, ChaosToken::Numeric(-1));
    assert_eq!(read(&window), (2, 6));

    let done = window.skip();
    let logged = done.events().iter().find_map(|event| match event {
        Event::SkillTestFailed {
            total, difficulty, ..
        } => Some((*total, *difficulty)),
        _ => None,
    });
    assert_eq!(logged, Some((2, 6)));
}

#[test]
fn with_no_test_in_flight_there_is_nothing_to_read() {
    let session = board(seat(1), ChaosToken::Numeric(0)).session();
    assert_eq!(
        verdict_as_it_stands(session.state(), TEST_REGISTRIES.cards, &[]),
        None
    );
}

/// Previewing Perception reads what committing it reads: intellect 3 + 2.
#[test]
fn a_previewed_card_counts_as_it_would_once_committed() {
    // Hyperawareness keeps the window after the commit open to read at.
    let session = board(
        seat(1)
            .resources(1)
            .hand([PERCEPTION])
            .in_play([HYPERAWARENESS]),
        ChaosToken::Numeric(0),
    )
    .session()
    .test_skill(ROLAND, SkillKind::Intellect, 3)
    .skip();
    assert_eq!(read(&session), (3, 3), "nothing committed");
    assert_eq!(previewing(&session, &[PERCEPTION]), (5, 3));
    assert_eq!(read(&session), (3, 3), "a preview commits nothing");

    assert_eq!(read(&session.commit(&[PERCEPTION])), (5, 3));
}

/// Intellect 1 under two Haunted is -1, read as 0, and Perception's two icons
/// make it 1 and not 2. `glossary/Modifiers.md`: *"after all active modifiers
/// have been applied, any resultant value below zero is treated as zero"*.
#[test]
fn a_previewed_cards_icons_join_before_the_clamp_at_zero() {
    let session = board(
        seat(1)
            .skill(SkillKind::Intellect, 1)
            .resources(1)
            .hand([PERCEPTION])
            .in_play([HYPERAWARENESS])
            .threat_area([HAUNTED, HAUNTED]),
        ChaosToken::Numeric(0),
    )
    .session()
    .test_skill(ROLAND, SkillKind::Intellect, 3)
    .skip();
    assert_eq!(read(&session), (0, 3));
    assert_eq!(previewing(&session, &[PERCEPTION]), (1, 3));

    assert_eq!(read(&session.commit(&[PERCEPTION])), (1, 3));
}
