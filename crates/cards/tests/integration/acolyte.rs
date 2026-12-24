//! Integration: Acolyte 01169 against the real corpus.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`):
//!
//! > **Spawn** - Any empty location.
//! > **Forced** - After Acolyte enters play: Place 1 doom on it.
//!
//! Ruling (<https://arkhamdb.com/card/01169>): *"Acolyte's **Forced** ability
//! triggers during setup."*
//!
//! `spawn_instructions.rs` covers the spawn line.

use card_dsl::dsl::{self, EnemyTarget, EventTiming};
use cards::impls::{acolyte, attic, cellar};
use cards::{codes, TEST_REGISTRIES, TEST_REGISTRY};
use game_core::creation::CreationInputs;
use game_core::engine::{board, EngineOutcome, OptionTarget, Registries, SetupCx};
use game_core::event::Event;
use game_core::scenario::{ScenarioId, ScenarioModule, ScenarioRegistry};
use game_core::state::{
    AbilitySource, EnemyId, GameStateBuilder, InvestigatorId, LocationId, MythosPhaseFrame,
    MythosResume, Owner, Phase,
};
use game_core::test_support::{
    enemy, location, roster_entry, seat, start_keeping_hands, stock_inputs, test_inv, TestSession,
    NO_OP_MODULE,
};
use game_core::{assert_event_count, assert_event_sequence, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const HALLWAY: LocationId = LocationId(10);
const ATTIC: LocationId = LocationId(11);
const CELLAR: LocationId = LocationId(12);

/// `INV` in the Hallway at Mythos step 1.4 with an Acolyte to draw, the Attic
/// and the Cellar empty.
fn drawing_an_acolyte() -> GameStateBuilder {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HALLWAY).as_card(codes::HALLWAY))
        .with_location(location(ATTIC).as_card(attic::CODE))
        .with_location(location(CELLAR).as_card(cellar::CODE))
        .with_seat(seat(1).at(HALLWAY))
        .with_phase(Phase::Mythos)
        .with_phase_anchor(MythosPhaseFrame {
            resume: MythosResume::AfterDraws,
        })
        .with_mythos_draw_remaining([INV])
        .with_encounter_deck([acolyte::CODE])
}

/// The one enemy in play and the doom on it.
#[track_caller]
fn sole_enemy(session: &TestSession) -> (EnemyId, u8) {
    let enemies = &session.state().enemies;
    assert_eq!(enemies.len(), 1, "one enemy is in play");
    let (&id, enemy) = enemies.first_key_value().expect("just counted");
    assert_eq!(enemy.code, acolyte::CODE);
    (id, enemy.in_play.doom)
}

#[test]
fn drawn_from_the_encounter_deck_it_places_one_doom_on_itself() {
    let session = drawing_an_acolyte()
        .session()
        .confirm()
        .pick(OptionTarget::Location(CELLAR));

    session.assert_at_turn_menu(INV);
    let (id, doom) = sole_enemy(&session);
    assert_eq!(doom, 1);
    assert_event_count!(session.events(), 1, Event::DoomPlaced { .. });
    assert_event_sequence!(
        session.events(),
        Event::EnemySpawned { location: CELLAR, .. },
        Event::DoomPlaced { on: AbilitySource::Enemy(on), amount: 1 } if *on == id,
    );
}

/// The lone Forced ability waits for its "Resolve" on the enemy itself.
#[test]
fn in_interactive_play_its_forced_ability_waits_on_the_enemy() {
    let waiting = drawing_an_acolyte()
        .with_interactive_acknowledge(true)
        .session()
        .confirm()
        .pick(OptionTarget::DrawnEncounterCard)
        .pick(OptionTarget::Location(ATTIC));

    let (id, doom) = sole_enemy(&waiting);
    assert_eq!(doom, 0, "nothing is placed before the pick");
    assert_eq!(waiting.offered_targets(), [Some(OptionTarget::Enemy(id))]);
    assert_eq!(waiting.offered_labels(), ["Resolve"]);
    assert_eq!(waiting.timing_cell(), Some(EventTiming::After));

    let session = waiting.pick(OptionTarget::Enemy(id));
    assert_eq!(sole_enemy(&session), (id, 1));
}

/// `glossary/Leaves_Play.md`: *"All tokens on the card are returned to the
/// token pool."*
#[test]
fn its_doom_leaves_play_with_it() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HALLWAY).as_card(codes::HALLWAY))
        .with_seat(seat(1).at(HALLWAY))
        .with_enemy(enemy(1).as_card(acolyte::CODE).at(HALLWAY).doom(1))
        .open_turn(INV)
        .session();
    assert_eq!(board::doom_in_play(session.state()), 1);

    let session = session.resolve(
        INV,
        &dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
    );
    assert!(session.state().enemies.is_empty(), "defeated");
    assert_eq!(board::doom_in_play(session.state()), 0);
}

/// Everyone starts in the Hallway, and an Acolyte waits in the Attic.
fn acolyte_in_the_attic(cx: &mut SetupCx) -> EngineOutcome {
    let hallway = cx.put_location_into_play(&codes::HALLWAY);
    cx.put_location_into_play(&attic::CODE);
    cx.start_investigators_at(hallway);
    cx.set_aside(&acolyte::CODE);
    cx.put_set_aside_card_into_play(&acolyte::CODE, Some(&attic::CODE), Owner::EncounterDeck)
}

static ACOLYTE_IN_THE_ATTIC: ScenarioModule = ScenarioModule {
    setup: acolyte_in_the_attic,
    ..NO_OP_MODULE
};

fn module_for(id: &ScenarioId) -> Option<&'static ScenarioModule> {
    (id.as_str() == "acolyte-in-the-attic").then_some(&ACOLYTE_IN_THE_ATTIC)
}

#[test]
fn put_into_play_by_a_setup_it_has_one_doom_when_round_one_begins() {
    let inputs = CreationInputs {
        scenario_id: ScenarioId::new("acolyte-in-the-attic"),
        ..stock_inputs(vec![roster_entry(test_inv(1), vec![])])
    };
    let session = start_keeping_hands(
        &inputs,
        Registries {
            cards: &TEST_REGISTRY,
            scenarios: &ScenarioRegistry { module_for },
        },
    );

    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().round, 1);
    assert_eq!(sole_enemy(&session).1, 1);
    assert_event_sequence!(
        session.events(),
        Event::DoomPlaced {
            on: AbilitySource::Enemy(_),
            amount: 1
        },
        Event::PhaseStarted {
            phase: Phase::Investigation
        },
    );
    assert_no_event!(
        session.events(),
        Event::PhaseStarted {
            phase: Phase::Mythos
        }
    );
}
