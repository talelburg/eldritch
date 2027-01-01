//! Hunting Shadow 01135, drawn from the real corpus: *"Peril. **Revelation** -
//! You must either (choose one): Spend 1 clue or take 2 damage."*

use cards::impls::hunting_shadow;
use cards::TEST_REGISTRIES;
use game_core::engine::{PromptNature, Responder};
use game_core::event::Event;
use game_core::state::{GameStateBuilder, InvestigatorId, LocationId};
use game_core::test_support::{location, seat, TestSession};
use game_core::{assert_event, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);

/// Investigator 1, holding `held` clues, draws Hunting Shadow beside another
/// investigator.
fn drawn_holding(held: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE))
        .with_seat(seat(INV.0).at(HERE).clues(held))
        .with_seat(seat(OTHER.0).at(HERE).clues(3))
        .at_encounter_draw([INV])
        .with_encounter_deck([hunting_shadow::CODE])
        .session()
        .confirm()
}

/// Investigator 1's clues and damage.
fn clues_and_damage(session: &TestSession) -> (u8, u8) {
    let inv = &session.state().investigators[&INV];
    (inv.clues, inv.damage())
}

#[test]
fn with_a_clue_you_may_spend_it() {
    let session = drawn_holding(2);
    assert_eq!(session.prompt().responder, Responder::Investigator(INV));
    assert_eq!(session.offered_labels(), ["Spend 1 clue", "Take 2 damage"]);

    // No skill test sits between the Revelation and its choice, and the card
    // still waits for the pick before it is discarded.
    assert_eq!(session.prompt().nature, PromptNature::Decision);
    assert!(session.state().encounter_discard.is_empty());

    let session = session.pick_nth(0);
    assert_eq!(clues_and_damage(&session), (1, 0));
    assert_event!(
        session.events(),
        Event::CluesSpent {
            investigator: INV,
            count: 1
        }
    );
    assert_eq!(session.state().encounter_discard, [hunting_shadow::CODE]);
}

#[test]
fn with_a_clue_you_may_take_the_damage() {
    let session = drawn_holding(2).pick_nth(1);
    assert_eq!(clues_and_damage(&session), (2, 2));
    assert_no_event!(session.events(), Event::CluesSpent { .. });
}

/// The other investigator's clues are not yours to spend.
#[test]
fn with_no_clues_the_damage_is_dealt_and_nothing_is_asked() {
    let session = drawn_holding(0);
    assert!(session.state().resolving_encounter_card().is_none());
    assert_eq!(clues_and_damage(&session), (0, 2));
    assert_eq!(session.state().investigators[&OTHER].clues, 3);
    assert_eq!(session.state().encounter_discard, [hunting_shadow::CODE]);
}

#[test]
fn peril_bars_the_other_investigator_while_you_choose() {
    let session = drawn_holding(1);
    assert!(session.state().is_barred_by_peril(OTHER));
    assert!(!session.state().is_barred_by_peril(INV));

    let session = session.pick_nth(0);
    assert!(!session.state().is_barred_by_peril(OTHER));
}
