//! `EnemyTarget::ThisEnemy`: the enemy the ability is on, for every effect that
//! takes an enemy.

use super::*;

fn every_effect_on_this_enemy() -> [Effect; 6] {
    let this = || EnemyTarget::ThisEnemy;
    [
        dsl::deal_damage_to_enemy(this(), 1),
        dsl::heal_enemy(this(), 1),
        dsl::disengage(this()),
        dsl::auto_evade(this()),
        dsl::place_doom_on_enemy(this(), 1u8),
        dsl::add_enemy_to_victory_display(this()),
    ]
}

/// [`INV`]'s turn, engaged with a damaged [`ENEMY`].
fn engaged() -> GameStateBuilder {
    at_turn_menu(seat(1).at(HERE))
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).health(3).damage(1).engaged_with(INV))
}

fn from(source: AbilitySource) -> EvalContext {
    EvalContext::for_controller_with_source(INV, source)
}

#[test]
fn every_effect_reaches_the_enemy_the_ability_is_on() {
    for effect in every_effect_on_this_enemy() {
        let ctx = from(AbilitySource::Enemy(ENEMY));
        let board = engaged().build();
        assert!(
            effect_can_change_state(&board, TEST_REGISTRIES.cards, &ctx, &effect),
            "{effect:?}"
        );
        let session = engaged().session().resolve_in(ctx, &effect);
        session.assert_at_turn_menu(INV);
        assert!(!session.events().is_empty(), "{effect:?} did nothing");
    }
}

#[test]
fn an_effect_on_this_enemy_is_rejected_when_the_ability_is_on_no_enemy() {
    for effect in every_effect_on_this_enemy() {
        for ctx in [ctx(), from(AbilitySource::Location(HERE))] {
            let board = engaged().build();
            assert!(
                effect_can_change_state(&board, TEST_REGISTRIES.cards, &ctx, &effect),
                "a fault is not proven inert, so that it is rejected: {effect:?}"
            );
            engaged()
                .session()
                .assert_rejects(|s| s.resolve_in(ctx, &effect));
        }
    }
}

#[test]
fn an_effect_on_this_enemy_does_nothing_once_it_has_left_play() {
    for effect in every_effect_on_this_enemy() {
        let ctx = from(AbilitySource::Enemy(EnemyId(999)));
        let board = engaged().build();
        assert!(
            !effect_can_change_state(&board, TEST_REGISTRIES.cards, &ctx, &effect),
            "{effect:?}"
        );
        let session = engaged().session().resolve_in(ctx, &effect);
        session.assert_at_turn_menu(INV);
        assert_eq!(session.events(), [], "{effect:?}");
    }
}
