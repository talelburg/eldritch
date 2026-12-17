//! Cunning Distraction 01078 end-to-end against the real corpus.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01078):
//!
//! > <b>Evade.</b> Automatically evade all enemies at your location.
//!
//! Rulings (<https://arkhamdb.com/card/01078>), in part:
//!
//! > This effect will evade and exhaust all enemies in your location, even
//! > those that you're not engaged with (***Aloof***, and those engaged with
//! > other players).
//!
//! > […] if an ability automatically evades 1 or more enemies, no skill test is
//! > made for the evasion attempt whatsoever.
//!
//! Aloof is not modelled, so the Aloof clause is tested through what it means
//! for the board: an enemy at your location engaged with no one.
//!
//! Runs against `cards::TEST_REGISTRIES`.
//!
//! Guts 01089 is the deck filler, the card Pickpocketing draws.

use cards::impls::{cunning_distraction, frozen_in_fear, guts, pickpocketing};
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::{self, PlaySource, TurnAction};
use game_core::event::Event;
use game_core::state::{CardCode, EnemyId, GameStateBuilder, InvestigatorId, LocationId, Zone};
use game_core::test_support::{self, seat, BoardLookup as _, Seat, StagedEnemy, TestSession};
use game_core::{assert_event, assert_event_count, assert_no_event};

const INV: InvestigatorId = InvestigatorId(1);
const INV2: InvestigatorId = InvestigatorId(2);
const HERE: LocationId = LocationId(10);
const ELSEWHERE: LocationId = LocationId(11);
/// Engaged with investigator 1.
const ENGAGED: EnemyId = EnemyId(100);
/// At `HERE`, engaged with no one.
const UNENGAGED: EnemyId = EnemyId(101);
/// At `HERE`, engaged with investigator 2.
const OTHERS: EnemyId = EnemyId(102);
/// At `ELSEWHERE`.
const AWAY: EnemyId = EnemyId(103);

/// A ready enemy dealing 1 damage, standing at `at`.
fn enemy_at(id: EnemyId, at: LocationId) -> StagedEnemy {
    test_support::enemy(id)
        .attack_damage(1)
        .attack_horror(0)
        .at(at)
}

/// Investigator `id` at `HERE` with 3 actions and 5 resources.
fn survivor(id: u32) -> Seat {
    seat(id).at(HERE).actions(3).resources(5)
}

/// The two-location board on investigator 1's open turn: investigator 1 holds
/// Cunning Distraction, investigator 2 stands beside them, and the enemies are
/// placed as their constants say. `include` picks which of them are in play.
fn board(first: Seat, include: &[EnemyId]) -> TestSession {
    let mut builder = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_location(test_support::location(HERE))
        .with_location(test_support::location(ELSEWHERE))
        .with_seat(first.hand([cunning_distraction::CODE]))
        .with_seat(survivor(2));
    for &id in include {
        builder = match id {
            ENGAGED => builder.with_enemy(enemy_at(id, HERE).engaged_with(INV)),
            OTHERS => builder.with_enemy(enemy_at(id, HERE).engaged_with(INV2)),
            AWAY => builder.with_enemy(enemy_at(id, ELSEWHERE)),
            _ => builder.with_enemy(enemy_at(id, HERE)),
        };
    }
    builder.open_turn(INV).session()
}

fn play() -> TurnAction {
    TurnAction::PlayCard {
        investigator: INV,
        source: PlaySource::Hand(0),
    }
}

#[test]
fn it_evades_and_exhausts_every_enemy_at_your_location_engaged_or_not() {
    let s = board(survivor(1), &[ENGAGED, UNENGAGED, OTHERS, AWAY]).take(&play());

    s.assert_at_turn_menu(INV);
    for id in [ENGAGED, UNENGAGED, OTHERS] {
        let e = &s.state().enemies[&id];
        assert!(e.exhausted, "{id:?} is exhausted");
        assert_eq!(
            s.state().engaged_investigator(e.id),
            None,
            "{id:?} is engaged with no one"
        );
        assert_event!(
            s.events(),
            Event::EnemyEvaded { enemy, investigator } if *enemy == id && *investigator == INV
        );
    }
    let away = &s.state().enemies[&AWAY];
    assert!(!away.exhausted, "an enemy elsewhere is not evaded");
    assert_event_count!(s.events(), 3, Event::EnemyEvaded { .. });
    assert_event!(
        s.events(),
        Event::CardDiscarded { from: Zone::Hand, code, .. } if *code == CardCode::new(cunning_distraction::CODE)
    );
}

#[test]
fn no_skill_test_is_made_for_the_evasion() {
    let s = board(survivor(1), &[UNENGAGED]).take(&play());

    assert_event!(s.events(), Event::EnemyEvaded { .. });
    assert_no_event!(s.events(), Event::SkillTestStarted { .. });
    assert_no_event!(s.events(), Event::SkillTestSucceeded { .. });
}

#[test]
fn as_an_evade_it_provokes_no_attack_of_opportunity() {
    let s = board(survivor(1), &[ENGAGED]).take(&play());

    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].actions_remaining,
        2,
        "the play is the one action spent",
    );
    assert_no_event!(s.events(), Event::DamagePlacedOnInvestigator { .. });
}

/// Playing it performs an evade action, so Frozen in Fear's surcharge on
/// *"The first time you perform one of the following actions (move, fight, or
/// evade) each round"* reaches it. Its ruling (<https://arkhamdb.com/card/01164>)
/// names the designators: *"Also applies to \[action\] card abilities with
/// action designators (**Move**, **Fight**, **Evade**)."* The play costs its 1
/// action and 1 more.
#[test]
fn under_frozen_in_fear_the_play_is_surcharged_as_an_evade_action() {
    let s = board(survivor(1).threat_area([frozen_in_fear::CODE]), &[ENGAGED]).take(&play());

    s.assert_at_turn_menu(INV);
    assert_event!(s.events(), Event::EnemyEvaded { .. });
    assert_eq!(
        s.state().investigators[&INV].actions_remaining,
        1,
        "3 actions, 2 spent on the play",
    );
}

#[test]
fn with_no_enemy_at_your_location_it_cannot_be_played() {
    let s = board(survivor(1), &[AWAY]);
    assert!(
        !enumerate::legal_actions(s.state(), TEST_REGISTRIES.cards).contains(&play()),
        "not offered with nothing to evade",
    );

    s.assert_rejects(|s| s.submit_off_menu(&play()));
}

/// Each enemy is evaded in turn, and each `EnemyEvaded` has its own "after"
/// cell, but both wait until the whole effect has resolved
/// (`glossary/Effects.md`: *"All aspects of an effect have timing priority over
/// all "after..." triggering conditions that might arise as a consequence of
/// that effect."*). So Pickpocketing is offered with every enemy already
/// evaded.
#[test]
fn pickpocketing_reacts_once_every_enemy_is_evaded() {
    let s = board(
        survivor(1)
            .in_play([pickpocketing::CODE])
            .deck([guts::CODE]),
        &[ENGAGED, UNENGAGED],
    )
    .take(&play());

    let pickpocketing = s.state().card(INV, pickpocketing::CODE);
    assert_eq!(
        s.offered_at(&pickpocketing),
        1,
        "offered after the evasions"
    );
    assert!(s.state().enemies[&ENGAGED].exhausted);
    assert!(s.state().enemies[&UNENGAGED].exhausted);

    let s = s.pick(pickpocketing);
    s.assert_at_turn_menu(INV);
    assert_eq!(
        s.state().investigators[&INV].hand,
        [CardCode::new(guts::CODE)]
    );
}
