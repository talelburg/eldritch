//! False Lead 01136, drawn from the real corpus: *"**Revelation** - If you have
//! no clues, False Lead gains surge. If you have 1 or more clues, test
//! \[intellect\] (4). For each point you fail by, place 1 of your clues on your
//! location."*
//!
//! Ancient Evils 01166 is the card beneath it in the encounter deck, which a
//! surge draws: *"**Revelation** - Place 1 doom on the current agenda. This
//! effect can cause the current agenda to advance."*

use cards::impls::{ancient_evils, false_lead, ward_of_protection, working_a_hunch};
use cards::TEST_REGISTRIES;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, GameStateBuilder, InvestigatorId, LocationId, SkillKind,
};
use game_core::test_support::{location, seat, BoardLookup as _, Seat, TestSession};
use game_core::{assert_event, assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);

/// Investigator 1 with `intellect`, 0 in every other skill, and `held` clues.
fn holding(held: u8, intellect: i8) -> Seat {
    seat(INV.0)
        .at(HERE)
        .clues(held)
        .skill(SkillKind::Willpower, 0)
        .skill(SkillKind::Intellect, intellect)
        .skill(SkillKind::Combat, 0)
        .skill(SkillKind::Agility, 0)
}

/// `drawer` draws False Lead at a location with no clues. The bag holds only a
/// 0.
fn drawn_by(drawer: Seat) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(drawer)
        .at_encounter_draw([INV])
        .with_encounter_deck([false_lead::CODE, ancient_evils::CODE])
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .confirm()
}

/// The clues investigator 1 has, and those on their location.
fn clues(session: &TestSession) -> (u8, u8) {
    (
        session.state().investigators[&INV].clues,
        session.state().location(HERE).clues,
    )
}

/// False Lead resolved and nothing was drawn after it.
#[track_caller]
fn assert_no_surge(session: &TestSession) {
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().encounter_discard, [false_lead::CODE]);
    assert_eq!(session.state().encounter_deck.len(), 1);
}

#[test]
fn each_point_you_fail_by_places_a_clue() {
    let session = drawn_by(holding(5, 1)).commit(&[]);
    assert_no_surge(&session);
    assert_eq!(clues(&session), (2, 3));
    assert_event_count!(session.events(), 1, Event::CluesPlaced { .. });
    assert_event!(session.events(), Event::CluesPlaced { count: 3, .. });
}

#[test]
fn failing_by_more_than_your_clues_places_them_all() {
    let session = drawn_by(holding(2, 1)).commit(&[]);
    assert_no_surge(&session);
    assert_eq!(clues(&session), (0, 2));
}

#[test]
fn passing_intellect_4_places_none() {
    let session = drawn_by(holding(2, 4)).commit(&[]);
    assert_no_surge(&session);
    assert_eq!(clues(&session), (2, 0));
    assert_no_event!(session.events(), Event::CluesPlaced { .. });
}

/// Working a Hunch 01037: *"Discover 1 clue at your location."*
#[test]
fn a_placed_clue_can_be_discovered_again() {
    let session = drawn_by(
        holding(1, 3)
            .hand([working_a_hunch::CODE])
            .resources(5)
            .actions(3),
    )
    .commit(&[]);
    assert_eq!(clues(&session), (0, 1));
    // The player window as their turn begins.
    let session = session.pick(OptionTarget::HandCard {
        investigator: INV,
        hand_index: 0,
    });
    assert_eq!(clues(&session), (1, 0));
}

/// The next card is drawn once False Lead has been discarded.
#[test]
fn with_no_clues_it_surges() {
    let session = drawn_by(holding(0, 0));
    session.assert_at_turn_menu(INV);
    assert!(session.state().encounter_deck.is_empty());
    assert_event_sequence!(
        session.events(),
        Event::CardDiscarded { code, .. } if *code == false_lead::CODE,
        Event::CardRevealed { code, .. } if *code == ancient_evils::CODE,
    );
    assert_no_event!(session.events(), Event::SkillTestStarted { .. });
}

/// Ward of Protection 01065: *"Cancel that card's revelation effect."*
#[test]
fn cancelled_by_ward_of_protection_it_does_not_surge() {
    let session = drawn_by(holding(0, 0).hand([ward_of_protection::CODE]).resources(5));
    let session = session.pick(OptionTarget::HandCardByCode {
        investigator: INV,
        code: ward_of_protection::CODE,
    });
    assert_no_surge(&session);
}
