//! Integration: Wizard of the Order 01170 against the real corpus.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Spawn** - Any empty location.
//! > Retaliate.
//! > **Forced** - At the end of the mythos phase: Place 1 doom on Wizard of the
//! > Order.
//!
//! He has no rulings. `spawn_instructions.rs` covers the spawn line, and
//! `on_the_lam.rs` his retaliate.
//!
//! The Mythos phase places its own doom at step 1.2 and checks the threshold at
//! step 1.3, both before its end at step 1.5.

use card_dsl::dsl::EventTiming;
use cards::impls::{attic, guts, wizard_of_the_order};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Responder};
use game_core::event::Event;
use game_core::state::{
    AbilitySource, EnemyId, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame,
    MythosResume, Phase,
};
use game_core::test_support::{agenda, enemy, location, seat, TestSession};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HALLWAY: LocationId = LocationId(10);
/// Where the Wizards stand, away from everyone.
const ATTIC: LocationId = LocationId(11);
const WIZARD: EnemyId = EnemyId(1);
const SECOND_WIZARD: EnemyId = EnemyId(2);

/// `INV` in the Hallway, and the Attic beside it, under an agenda that
/// `threshold` doom advances.
fn board(threshold: u8) -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HALLWAY).as_card(codes::HALLWAY))
        .with_location(location(ATTIC).as_card(attic::CODE))
        .with_seat(seat(1).at(HALLWAY).deck([guts::CODE; 3]))
        .with_agenda_deck([
            agenda("_wo_agenda", threshold),
            agenda("_wo_agenda_next", 99),
        ])
}

/// [`board`] at the end of a round, with the Wizard in the Attic. The
/// encounter deck is Wolf-Man Drews, who are discarded with no Downtown in play.
fn round_ending(threshold: u8) -> GameStateBuilder {
    without_the_wizard(threshold).with_enemy(enemy(1).as_card(wizard_of_the_order::CODE).at(ATTIC))
}

fn without_the_wizard(threshold: u8) -> GameStateBuilder {
    board(threshold)
        .ending_upkeep_phase()
        .with_encounter_deck([codes::WOLF_MAN_DREW, codes::WOLF_MAN_DREW])
}

/// One Mythos phase, from the encounter draw it stops at to `INV`'s turn.
fn finish_the_mythos_phase(session: TestSession) -> TestSession {
    session.assert_at_encounter_draw();
    let session = session.confirm();
    session.assert_at_turn_menu(INV);
    session
}

fn end_turn(session: TestSession) -> TestSession {
    session.take(&TurnAction::EndTurn)
}

/// The doom on `wizard`.
fn doom_on(session: &TestSession, wizard: EnemyId) -> u8 {
    session.state().enemies[&wizard].in_play.doom
}

#[test]
fn he_gains_one_doom_at_the_end_of_each_mythos_phase() {
    let drawing = round_ending(9).session();
    assert_eq!(doom_on(&drawing, WIZARD), 0, "not before the phase's end");

    let session = finish_the_mythos_phase(drawing);
    assert_eq!(doom_on(&session, WIZARD), 1);
    assert_event_sequence!(
        session.events(),
        Event::PhaseEnded {
            phase: Phase::Mythos
        },
        Event::DoomPlaced {
            on: AbilitySource::Enemy(WIZARD),
            amount: 1
        },
        Event::PhaseStarted {
            phase: Phase::Investigation
        },
    );

    let session = finish_the_mythos_phase(end_turn(session));
    assert_eq!(doom_on(&session, WIZARD), 2);
}

/// Step 1.2's doom and his own meet the threshold of 2, but only after step 1.3
/// has checked it.
#[test]
fn his_doom_never_advances_the_agenda_at_the_end_of_the_phase() {
    let session = finish_the_mythos_phase(round_ending(2).session());
    assert_eq!(session.state().agenda_doom(), 1);
    assert_eq!(doom_on(&session, WIZARD), 1);
    assert_no_event!(session.events(), Event::AgendaAdvanced { .. });
    assert_eq!(session.state().agenda_index, 0);
}

/// By the second check the agenda holds 2 of its 3 doom.
#[test]
fn his_doom_counts_at_the_next_threshold_check() {
    let short = end_turn(finish_the_mythos_phase(without_the_wizard(3).session()));
    short.assert_at_encounter_draw();
    assert_no_event!(short.events(), Event::AgendaAdvanced { .. });

    let advanced = end_turn(finish_the_mythos_phase(round_ending(3).session()));
    advanced.assert_at_encounter_draw();
    assert_event!(advanced.events(), Event::AgendaAdvanced { from: 0 });
    assert_eq!(advanced.state().agenda_index, 1);
    assert_eq!(doom_on(&advanced, WIZARD), 0, "the advance cleared it");
}

/// [`board`] at the end of the Mythos phase, once everyone has drawn.
fn mythos_ending() -> GameStateBuilder {
    board(9)
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_enemy(enemy(1).as_card(wizard_of_the_order::CODE).at(ATTIC))
}

/// The lone Forced ability waits for its "Resolve" on the enemy itself.
#[test]
fn in_interactive_play_his_forced_ability_waits_on_him() {
    let waiting = mythos_ending().with_interactive_acknowledge(true).session();
    assert_eq!(doom_on(&waiting, WIZARD), 0);
    assert_eq!(
        waiting.offered_targets(),
        [Some(OptionTarget::Enemy(WIZARD))]
    );
    assert_eq!(waiting.offered_labels(), ["Resolve"]);
    assert_eq!(waiting.timing_cell(), Some(EventTiming::At));

    let session = waiting.pick(OptionTarget::Enemy(WIZARD));
    assert_eq!(doom_on(&session, WIZARD), 1);
}

/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"If two or more forced
/// abilities (including delayed effects) would resolve at the same time, the
/// lead investigator determines the order in which the abilities resolve."*
#[test]
fn the_lead_orders_two_wizards() {
    let lead = InvestigatorId(2);
    let ordering = mythos_ending()
        .with_seat(seat(2).at(HALLWAY))
        .with_lead(lead)
        .with_enemy(enemy(2).as_card(wizard_of_the_order::CODE).at(ATTIC))
        .session();
    assert_eq!(ordering.prompt().responder, Responder::Lead(lead));
    assert_eq!(
        ordering.offered_targets(),
        [WIZARD, SECOND_WIZARD].map(|id| Some(OptionTarget::Enemy(id)))
    );

    let doom =
        |session: &TestSession| [WIZARD, SECOND_WIZARD].map(|wizard| doom_on(session, wizard));

    let other_waits = ordering.pick(OptionTarget::Enemy(SECOND_WIZARD));
    assert_eq!(doom(&other_waits), [0, 1]);
    assert_eq!(
        other_waits.offered_targets(),
        [Some(OptionTarget::Enemy(WIZARD))]
    );
    let done = other_waits.pick(OptionTarget::Enemy(WIZARD));
    assert_eq!(doom(&done), [1, 1]);
    assert_eq!(done.state().phase, Phase::Investigation);
}
