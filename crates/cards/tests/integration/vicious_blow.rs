//! Vicious Blow 01025 end-to-end against the real `cards::REGISTRY`.
//!
//! The Guardian L0 skill commits to a Fight test and, on success, adds +1 to
//! the attack's damage via its `BoostAttackDamage(1)` result modifier.
//!
//! Runs against `cards::TEST_REGISTRIES`.

use card_dsl::card_data::CardCode;
use cards::impls::vicious_blow;
use cards::TEST_REGISTRIES;
use game_core::assert_event;
use game_core::engine::enumerate::TurnAction;
use game_core::event::Event;
use game_core::state::{
    ChaosBag, ChaosToken, EnemyId, GameStateBuilder, InvestigatorId, LocationId,
};
use game_core::test_support::{enemy, location, seat, TestSession};

const INV: InvestigatorId = InvestigatorId(1);
const ENEMY: EnemyId = EnemyId(100);
const HERE: LocationId = LocationId(10);

/// The controller (combat 3) engaged with one enemy (fight 2, health 10 so the
/// dealt damage is observable, not clamped), Vicious Blow in hand, a
/// `Numeric(0)` chaos bag for a deterministic success, fighting it and
/// committing `commit`.
fn fight_committing(commit: &[CardCode]) -> TestSession {
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(seat(1).at(HERE).hand([vicious_blow::CODE]))
        .with_location(location(HERE))
        // Co-located: Fight is location-gated.
        .with_enemy(enemy(ENEMY).fight(2).health(10).engaged_with(INV))
        .open_turn(INV)
        .with_chaos_bag(ChaosBag::new([ChaosToken::Numeric(0)]))
        .session()
        .take(&TurnAction::Fight {
            investigator: INV,
            enemy: ENEMY,
        })
        .commit(commit)
}

/// Committing Vicious Blow to a successful Fight deals `1 base + 1 = 2`.
#[test]
fn committing_vicious_blow_adds_one_attack_damage() {
    let session = fight_committing(&[vicious_blow::CODE]);

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::EnemyDamaged { amount: 2, .. });
    assert_eq!(session.state().enemies[&ENEMY].damage, 2);
}

/// The same Fight without committing Vicious Blow deals the base `1` —
/// confirms the +1 comes from the card, not the action.
#[test]
fn fight_without_vicious_blow_deals_base_damage() {
    let session = fight_committing(&[]);

    session.assert_at_turn_menu(INV);
    assert_event!(session.events(), Event::EnemyDamaged { amount: 1, .. });
    assert_eq!(session.state().enemies[&ENEMY].damage, 1);
}
