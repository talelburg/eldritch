//! Victoria Devereux 01140, a cultist who can be paid to leave.
//!
//! Printed text (`data/arkhamdb-snapshot/pack/core/core_encounter.json`),
//! verbatim:
//!
//! ```text
//! Spawn - Northside.
//! [action] Spend 5 resources: Parley. Add Victoria Devereux to the victory display.
//! ```
//!
//! Fight 3, evade 2, health 3, damage 1, horror 0. Victory 1.
//!
//! Rulings (<https://arkhamdb.com/card/01140>): *"Using the **Parley** ability
//! to add this enemy to your victory display does not count as defeating this
//! enemy (for purposes of Roland's ability, Evidence!, etc)."* and *"Defeating
//! this enemy as normal will also add it to your victory display."*

use cards::impls::{northside, roland_banks, victoria_devereux};
use cards::{codes, TEST_REGISTRIES};
use game_core::engine::enumerate::{self, TurnAction};
use game_core::event::Event;
use game_core::state::{
    AbilityAddress, AbilitySource, ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId,
    LocationId, SkillKind,
};
use game_core::test_support::{
    enemy, location, seat, BoardLookup as _, Printed, StagedEnemy, TestSession,
};
use game_core::{assert_event, assert_no_event};

use crate::common;

const INV: InvestigatorId = InvestigatorId(1);
const HERE: LocationId = LocationId(10);
const NORTHSIDE: LocationId = LocationId(11);
const VICTORIA: EnemyId = EnemyId(100);

const PARLEY: TurnAction = TurnAction::ActivateAbility {
    investigator: INV,
    source: AbilitySource::Enemy(VICTORIA),
    address: AbilityAddress::Printed(0),
};

const FIGHT: TurnAction = TurnAction::Fight {
    investigator: INV,
    enemy: VICTORIA,
};

fn victoria() -> StagedEnemy<Printed> {
    enemy(VICTORIA).as_card(victoria_devereux::CODE)
}

/// The open turn of an investigator with `resources`, and Roland Banks in
/// play, at a location with a clue for him to discover. `victoria` is there.
fn facing(victoria: StagedEnemy<Printed>, resources: u8) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).clues(1))
        .with_seat(
            seat(INV.0)
                .at(HERE)
                .resources(resources)
                .skill(SkillKind::Combat, 3)
                .in_play([roland_banks::CODE]),
        )
        .with_enemy(victoria)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .session()
}

fn parley_is_offered(session: &TestSession) -> bool {
    enumerate::legal_actions(session.state(), TEST_REGISTRIES.cards).contains(&PARLEY)
}

#[test]
fn drawn_from_the_encounter_deck_she_spawns_at_northside() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(location(HERE).as_card(codes::RIVERTOWN))
        .with_location(location(NORTHSIDE).as_card(northside::CODE))
        .with_seat(seat(INV.0).at(HERE))
        .at_encounter_draw([INV])
        .with_encounter_deck([victoria_devereux::CODE])
        .session()
        .confirm();

    session.assert_at_turn_menu(INV);
    let spawned = session.state().sole_enemy();
    assert_eq!(spawned.code, victoria_devereux::CODE);
    assert_eq!(spawned.current_location, Some(NORTHSIDE));
    assert_eq!(session.state().engaged_investigator(spawned.id), None);
}

/// Engaged and ready, she would make an attack of opportunity against any
/// action that provokes one. With a clue here, Roland's *"After you defeat an
/// enemy"* would be offered if this were a defeat.
#[test]
fn the_parley_spends_5_resources_and_adds_her_to_the_victory_display() {
    let session = facing(victoria().engaged_with(INV), 6).take(&PARLEY);

    session.assert_at_turn_menu(INV);
    let state = session.state();
    assert!(state.enemies.is_empty());
    assert_eq!(state.victory_display, [victoria_devereux::CODE]);
    assert!(state.encounter_discard.is_empty());
    assert_eq!(state.investigators[&INV].resources, 1);
    assert_eq!(state.investigators[&INV].actions_remaining, 2);
    assert_eq!(state.investigators[&INV].damage(), 0, "no attack");
    assert_event!(
        session.events(),
        Event::EnteredVictoryDisplay { code, victory: 1 } if *code == victoria_devereux::CODE
    );
    assert_no_event!(session.events(), Event::EnemyDefeated { .. });
}

#[test]
fn an_investigator_she_is_not_engaged_with_can_parley_too() {
    let session = facing(victoria().at(HERE), 5).take(&PARLEY);
    assert_eq!(session.state().victory_display, [victoria_devereux::CODE]);
}

#[test]
fn the_parley_needs_5_resources() {
    let with_5 = facing(victoria().at(HERE), 5);
    assert!(parley_is_offered(&with_5));

    let with_4 = facing(victoria().at(HERE), 4);
    assert!(!parley_is_offered(&with_4));
    let reason = with_4.assert_rejects(|s| s.submit_off_menu(&PARLEY));
    assert!(reason.contains("resources"), "{reason}");
}

/// An unarmed Fight deals 1 damage: she has 3 health.
#[test]
fn two_damage_does_not_defeat_her() {
    let session = facing(victoria().engaged_with(INV).damage(1), 0)
        .take(&FIGHT)
        .commit(&[]);
    assert_eq!(session.state().enemy(VICTORIA).damage, 2);
    assert_no_event!(session.events(), Event::EnemyDefeated { .. });
}

/// She has 1 health left, so an unarmed Fight defeats her.
#[test]
fn defeating_her_adds_her_to_the_victory_display_and_offers_rolands_reaction() {
    let session = facing(victoria().engaged_with(INV).damage(2), 0)
        .take(&FIGHT)
        .commit(&[]);

    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy: VICTORIA, by: Some(by) } if *by == INV
    );
    assert_eq!(session.state().victory_display, [victoria_devereux::CODE]);
    let roland = session.state().card(INV, roland_banks::CODE);
    assert_eq!(session.offered_at(&roland), 1);
}

#[test]
fn she_prints_fight_3_and_evade_2() {
    common::assert_fight_and_evade(&victoria_devereux::CODE, 3, 2);
}

/// Gaining a resource provokes her attack of opportunity.
#[test]
fn her_attack_deals_one_damage_and_no_horror() {
    let session =
        facing(victoria().engaged_with(INV), 0).take(&TurnAction::Resource { investigator: INV });
    let inv = &session.state().investigators[&INV];
    assert_eq!((inv.damage(), inv.horror()), (1, 0));
}
