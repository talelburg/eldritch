//! Roland Banks (01001) reacts from a **roster-seated** investigator — his
//! `[reaction]` fires with NO manual `cards_in_play` injection, sourced from
//! the investigator card via the unified `controlled_card_instances()` scan.
//!
//! Caps once per round through `investigator_card.ability_usage`.
//!
//! Card text (`data/arkhamdb-snapshot/pack/core/core.json`, 01001):
//! > [reaction] After you defeat an enemy: Discover 1 clue at your
//! > location. (Limit once per round.)
//!
//! Integration test so it can run against `cards::TEST_REGISTRIES`.

use card_dsl::dsl::UsagePeriod;
use cards::TEST_REGISTRIES;
use game_core::engine::enumerate::TurnAction;
use game_core::engine::OptionTarget;
use game_core::event::Event;
use game_core::state::{
    AbilityUsageRecord, ChaosBag, ChaosToken, EnemyId, GameState, GameStateBuilder, InvestigatorId,
    LocationId, Phase, SkillTestId, UsageClock,
};
use game_core::test_support::{enemy, location, seat, BoardLookup as _, Share, TestSession};
use game_core::{assert_event, assert_no_event};

use crate::common::attacker;

const ROLAND: &str = "01001";
/// *"\[reaction\] When an enemy attack deals damage to Guard Dog: Deal 1 damage to
/// the attacking enemy."*
const GUARD_DOG: &str = "01021";

const INV: InvestigatorId = InvestigatorId(1);
/// A second investigator, at the same location.
const OTHER: InvestigatorId = InvestigatorId(2);
const ENEMY: EnemyId = EnemyId(100);
/// An enemy whose attack his Guard Dog answers.
const ATTACKER: EnemyId = EnemyId(101);
const HERE: LocationId = LocationId(10);

/// Roland, seated from his printed card (Combat 4), engaged with a 1-HP enemy.
/// His investigator card is the seat's own — `cards_in_play` is empty, proving
/// the reaction is found by the investigator-card scan, not the in-play scan.
fn seated_roland_with_enemy() -> GameState {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).at(HERE))
        .with_enemy(enemy(ENEMY).fight(1).health(1).engaged_with(INV))
        .with_location(location(HERE).clues(2))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .build();
    assert!(
        state.investigators[&INV].cards_in_play.is_empty(),
        "seated shape: no in-play injection"
    );
    state
}

/// Fight the enemy from `state`, committing nothing.
fn fight(state: GameState) -> TestSession {
    TestSession::new(state, TEST_REGISTRIES)
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        })
        .commit(&[])
}

#[test]
fn seated_roland_reaction_fires_with_no_in_play_injection() {
    let at_window = fight(seated_roland_with_enemy());
    // The reaction is offered on Roland's investigator card.
    let rolands_card = OptionTarget::CardInstance(
        at_window.state().investigators[&INV]
            .investigator_card
            .instance_id,
    );
    let session = at_window.pick(rolands_card);

    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy: e, by: Some(by) } if *e == ENEMY && *by == INV
    );
    assert_event!(
        session.events(),
        Event::CluePlaced { investigator, count: 1 } if *investigator == INV
    );
    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 1);

    // Usage bumped on the investigator CARD (the unified scan fires
    // it via `controlled_card_instances()`, so usage lives on the card's own
    // `ability_usage`, not `Investigator.ability_usage`): ability index 0, round 0.
    let inv = &session.state().investigators[&INV];
    assert_eq!(
        inv.investigator_card.ability_usage.get(&0),
        Some(&std::collections::BTreeMap::from([(
            INV,
            // The defeat lands at the Fight's ST.7, so the clock also reads
            // the test in flight — the first one minted.
            AbilityUsageRecord::new(
                UsageClock::new(0, Phase::Investigation, Some(INV)).during_test(SkillTestId(0)),
                1
            )
        )])),
        "seated Roland's reaction recorded one fire on investigator_card.ability_usage",
    );
}

#[test]
fn seated_roland_reaction_capped_once_per_round() {
    let mut state = seated_roland_with_enemy();
    // Pretend Roland already reacted this round — bump the investigator CARD's
    // usage (the unified scan reads `investigator_card.ability_usage`).
    state
        .investigators
        .get_mut(&INV)
        .unwrap()
        .investigator_card
        .bump_ability_usage(
            0,
            INV,
            UsagePeriod::Round,
            UsageClock::new(0, Phase::Investigation, None),
        );

    let session = fight(state);

    // No reaction window: the commit runs straight back to the menu.
    session.assert_at_turn_menu(INV);
    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy: e, by: Some(by) } if *e == ENEMY && *by == INV
    );
    // Limit exhausted → no second reaction → no clue moved.
    assert_no_event!(session.events(), Event::CluePlaced { .. });
    assert_eq!(session.state().locations[&HERE].clues, 2);
}

/// *"(Limit once per round.)"*: he reacts to a defeat on his turn, and a defeat
/// in the Enemy phase of the same round is not offered. Both defeats are his:
/// *"You can trigger Roland's \[reaction\] reaction after you use any card under
/// your control to defeat an enemy (e.g. Guard Dog)."*
/// (<https://arkhamdb.com/card/01001>).
#[test]
fn a_defeat_in_a_later_phase_of_the_same_round_is_not_offered() {
    let state = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            seat(1)
                .as_card(ROLAND)
                .at(HERE)
                .in_play([GUARD_DOG])
                // A card to draw at Upkeep.
                .deck(["01088", "01088"]),
        )
        .with_enemy(enemy(ENEMY).fight(1).health(1).engaged_with(INV))
        .with_enemy(attacker(ATTACKER, 1, 0).health(1).engaged_with(INV))
        .with_location(location(HERE).clues(2))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(INV)
        .build();
    let round = state.round;
    let rolands_card = state.investigators[&INV].card_anchor();
    let dog = state.card(INV, GUARD_DOG);

    let session = fight(state).pick(rolands_card);
    session.assert_at_turn_menu(INV);
    assert_eq!(session.state().locations[&HERE].clues, 1);

    let session = session
        .take(&TurnAction::EndTurn)
        .assign([(dog.clone(), Share::damage(1))]);
    assert_eq!(session.state().phase, Phase::Enemy);
    assert_eq!(session.state().round, round, "still the same round");

    // The dog's 1 damage defeats the attacker, with a clue still to discover.
    let session = session.pick(dog);
    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy, by: Some(by) } if *enemy == ATTACKER && *by == INV
    );
    session.assert_at_encounter_draw();
    assert_eq!(session.state().locations[&HERE].clues, 1);
    assert_eq!(session.state().investigators[&INV].clues, 1);
}

/// *"After **you** defeat an enemy"*: another investigator's defeat at his
/// location is not offered to him.
#[test]
fn another_investigators_defeat_does_not_offer_his_reaction() {
    let session = GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).as_card(ROLAND).at(HERE))
        .with_seat(seat(2).at(HERE))
        .with_seating([INV, OTHER])
        .with_enemy(enemy(ENEMY).fight(1).health(1).engaged_with(OTHER))
        .with_location(location(HERE).clues(2))
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .open_turn(OTHER)
        .session()
        .take(&TurnAction::Fight {
            investigator: OTHER,
            enemy: ENEMY,
        })
        .commit(&[]);

    session.assert_at_turn_menu(OTHER);
    assert_event!(
        session.events(),
        Event::EnemyDefeated { enemy, by: Some(by) } if *enemy == ENEMY && *by == OTHER
    );
    assert_eq!(session.state().locations[&HERE].clues, 2);
}
