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
//! `on_the_lam.rs` his retaliate and the 1 damage of his attack.
//!
//! The Mythos phase places its own doom at step 1.2 and checks the threshold at
//! step 1.3, both before its end at step 1.5.

use card_dsl::dsl::{self, EnemyTarget, EventPattern, EventTiming, InvestigatorTarget};
use cards::impls::{attic, guts, wizard_of_the_order};
use cards::{codes, TEST_REGISTRIES, TEST_REGISTRY};
use game_core::engine::enumerate::TurnAction;
use game_core::engine::{OptionTarget, Registries, Responder};
use game_core::event::Event;
use game_core::state::{
    self, AbilitySource, EnemyId, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame,
    MythosResume,
};
use game_core::test_support::{
    agenda, enemy, location, seat, BoardLookup as _, MockRegistry, TestSession,
};
use game_core::{assert_event, assert_event_sequence, assert_no_event};

use crate::common;

const INV: InvestigatorId = InvestigatorId(1);
const OTHER: InvestigatorId = InvestigatorId(2);
const HALLWAY: LocationId = LocationId(10);
/// Where the Wizards stand, away from everyone.
const ATTIC: LocationId = LocationId(11);
const WIZARD: EnemyId = EnemyId(1);
const SECOND_WIZARD: EnemyId = EnemyId(2);
/// A probe asset whose Forced ability gains its controller 1 resource at the
/// end of the Mythos phase. No card with a module but the Wizard stands there.
const PAYDAY: &str = "_wo_payday";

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
    without_the_wizard(threshold)
        .with_enemy(enemy(WIZARD).as_card(wizard_of_the_order::CODE).at(ATTIC))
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

#[test]
fn he_gains_one_doom_at_the_end_of_each_mythos_phase() {
    let drawing = round_ending(9).session();
    assert_eq!(
        drawing.state().enemy(WIZARD).in_play.doom,
        0,
        "not before the phase's end"
    );

    let session = finish_the_mythos_phase(drawing);
    assert_eq!(session.state().enemy(WIZARD).in_play.doom, 1);
    assert_event_sequence!(
        session.events(),
        Event::PhaseEnded {
            phase: state::Phase::Mythos
        },
        Event::DoomPlaced {
            on: AbilitySource::Enemy(WIZARD),
            amount: 1
        },
        Event::PhaseStarted {
            phase: state::Phase::Investigation
        },
    );

    let session = finish_the_mythos_phase(end_turn(session));
    assert_eq!(session.state().enemy(WIZARD).in_play.doom, 2);
}

/// Step 1.2's doom and his own meet the threshold of 2, but only after step 1.3
/// has checked it.
#[test]
fn his_doom_never_advances_the_agenda_at_the_end_of_the_phase() {
    let session = finish_the_mythos_phase(round_ending(2).session());
    assert_eq!(session.state().agenda_doom(), 1);
    assert_eq!(session.state().enemy(WIZARD).in_play.doom, 1);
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
    assert_eq!(
        advanced.state().enemy(WIZARD).in_play.doom,
        0,
        "the advance cleared it"
    );
}

/// [`board`] at the end of the Mythos phase, once everyone has drawn.
fn mythos_ending() -> GameStateBuilder {
    board(9)
        .with_phase(state::Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_enemy(enemy(WIZARD).as_card(wizard_of_the_order::CODE).at(ATTIC))
}

/// The lone Forced ability waits for its "Resolve" on the enemy itself.
#[test]
fn in_interactive_play_his_forced_ability_waits_on_him() {
    let waiting = mythos_ending().with_interactive_acknowledge(true).session();
    assert_eq!(waiting.state().enemy(WIZARD).in_play.doom, 0);
    assert_eq!(
        waiting.offered_targets(),
        [Some(OptionTarget::Enemy(WIZARD))]
    );
    assert_eq!(waiting.offered_labels(), ["Resolve"]);
    assert_eq!(waiting.timing_cell(), Some(EventTiming::At));

    let session = waiting.pick(OptionTarget::Enemy(WIZARD));
    assert_eq!(session.state().enemy(WIZARD).in_play.doom, 1);
}

/// `glossary/Priority_of_Simultaneous_Resolution.md`: *"If two or more forced
/// abilities (including delayed effects) would resolve at the same time, the
/// lead investigator determines the order in which the abilities resolve."*
#[test]
fn the_lead_orders_two_wizards() {
    let ordering = mythos_ending()
        .with_seat(seat(2).at(HALLWAY))
        .with_lead(OTHER)
        .with_enemy(
            enemy(SECOND_WIZARD)
                .as_card(wizard_of_the_order::CODE)
                .at(ATTIC),
        )
        .session();
    assert_eq!(ordering.prompt().responder, Responder::Lead(OTHER));
    assert_eq!(
        ordering.offered_targets(),
        [WIZARD, SECOND_WIZARD].map(|id| Some(OptionTarget::Enemy(id)))
    );

    let doom = |session: &TestSession| {
        [WIZARD, SECOND_WIZARD].map(|wizard| session.state().enemy(wizard).in_play.doom)
    };

    let other_waits = ordering.pick(OptionTarget::Enemy(SECOND_WIZARD));
    assert_eq!(doom(&other_waits), [0, 1]);
    assert_eq!(
        other_waits.offered_targets(),
        [Some(OptionTarget::Enemy(WIZARD))]
    );
    let done = other_waits.pick(OptionTarget::Enemy(WIZARD));
    assert_eq!(doom(&done), [1, 1]);
    assert_eq!(done.state().phase, state::Phase::Investigation);
}

/// The rule of [`the_lead_orders_two_wizards`], with the other ability another
/// card's: whichever of the two the lead picks resolves first.
#[test]
fn the_lead_orders_his_forced_ability_with_another_cards() {
    let cards = MockRegistry::new()
        .with_abilities(PAYDAY, || {
            dsl::abilities![dsl::forced_on_event(
                EventPattern::PhaseEnded {
                    phase: dsl::Phase::Mythos,
                },
                EventTiming::At,
                dsl::gain_resources(InvestigatorTarget::You, 1),
            )]
        })
        .over(&TEST_REGISTRY);
    let ordering = || {
        mythos_ending()
            .with_registries(Registries {
                cards,
                scenarios: TEST_REGISTRIES.scenarios,
            })
            .with_seat(seat(2).at(HALLWAY).resources(0).in_play([PAYDAY]))
            .session()
    };
    let wizard = OptionTarget::Enemy(WIZARD);
    let payday = ordering().state().card(OTHER, PAYDAY);
    // The Wizard's doom, and the resources of the probe's controller.
    let gained = |session: &TestSession| {
        let state = session.state();
        (
            state.enemy(WIZARD).in_play.doom,
            state.investigators[&OTHER].resources,
        )
    };

    assert_eq!(ordering().prompt().responder, Responder::Lead(INV));
    for (first, second, between) in [
        (wizard.clone(), payday.clone(), (1, 0)),
        (payday, wizard, (0, 1)),
    ] {
        let session = ordering();
        assert_eq!(session.offered_targets().len(), 2);
        let session = session.pick(first);
        assert_eq!(gained(&session), between);
        assert_eq!(session.offered_targets(), [Some(second.clone())]);
        assert_eq!(gained(&session.pick(second)), (1, 1));
    }
}

#[test]
fn he_prints_fight_4_and_evade_2() {
    common::assert_fight_and_evade(&wizard_of_the_order::CODE, 4, 2);
}

#[test]
fn he_is_defeated_by_the_second_damage() {
    let hit = |session: TestSession| {
        session.resolve(
            INV,
            &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
        )
    };
    let hurt = hit(board(9)
        .with_enemy(enemy(WIZARD).as_card(wizard_of_the_order::CODE).at(HALLWAY))
        .open_turn(INV)
        .session());
    assert_eq!(hurt.state().enemy(WIZARD).damage, 1, "still in play");
    assert!(hit(hurt).state().enemies.is_empty(), "health 2");
}
