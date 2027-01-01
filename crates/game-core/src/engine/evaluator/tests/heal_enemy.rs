//! `Effect::HealEnemy`: damage comes off an enemy.

use super::*;

const SECOND: EnemyId = EnemyId(101);

/// [`INV`]'s turn beside [`ENEMY`] and [`SECOND`], with this damage on them.
fn damaged(first: u8, second: u8) -> TestSession {
    at_turn_menu(seat(1).at(HERE))
        .with_location(location(HERE))
        .with_enemy(enemy(ENEMY).health(5).damage(first).at(HERE))
        .with_enemy(enemy(SECOND).health(5).damage(second).at(HERE))
        .session()
}

/// The effect of an ability on [`ENEMY`].
fn by_enemy() -> EvalContext {
    EvalContext::for_controller_with_source(INV, AbilitySource::Enemy(ENEMY))
}

/// Who was healed, by how much, and the damage each has left.
fn healed(session: &TestSession) -> Vec<(EnemyId, u8, u8)> {
    session
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::EnemyHealed {
                enemy,
                amount,
                new_damage,
            } => Some((*enemy, *amount, *new_damage)),
            _ => None,
        })
        .collect()
}

#[test]
fn healing_an_enemy_removes_the_amount() {
    let session = damaged(3, 3).resolve_in(by_enemy(), &dsl::heal_enemy(EnemyTarget::ThisEnemy, 2));

    assert_eq!(session.state().enemy(ENEMY).damage, 1);
    assert_eq!(session.state().enemy(SECOND).damage, 3, "not this enemy");
    assert_eq!(healed(&session), [(ENEMY, 2, 1)]);
    session.assert_at_turn_menu(INV);
}

/// `glossary/Heal.md`: *"If a card is healed for more damage or horror than it
/// currently has on it, remove as much of the indicated amount as possible."*
#[test]
fn healing_an_enemy_of_more_than_it_has_removes_all_of_it() {
    let session = damaged(1, 0).resolve_in(by_enemy(), &dsl::heal_enemy(EnemyTarget::ThisEnemy, 2));

    assert_eq!(session.state().enemy(ENEMY).damage, 0);
    assert_eq!(healed(&session), [(ENEMY, 1, 0)], "what was healed");
}

#[test]
fn healing_an_undamaged_enemy_or_by_0_does_nothing() {
    for (damage, amount) in [(0, 2), (3, 0)] {
        let session = damaged(damage, 0)
            .resolve_in(by_enemy(), &dsl::heal_enemy(EnemyTarget::ThisEnemy, amount));
        assert_eq!(session.state().enemy(ENEMY).damage, damage);
        assert_eq!(healed(&session), []);
        session.assert_at_turn_menu(INV);
    }
}

#[test]
fn healing_each_enemy_of_a_fan_out_heals_the_damaged_ones() {
    let session = damaged(0, 3).resolve(
        INV,
        &dsl::for_each(
            EnemyScope::at(LocationSet::Here),
            dsl::heal_enemy(EnemyTarget::Each, 1),
        ),
    );
    assert_eq!(healed(&session), [(SECOND, 1, 2)]);
    session.assert_at_turn_menu(INV);
}

/// The nearest enemy is found whether or not it is damaged. Two are tied here,
/// so the lead is asked, unless there is nothing to heal by.
#[test]
fn healing_the_nearest_enemy_asks_only_with_an_amount_to_heal() {
    let nearest = || EnemyTarget::Nearest(EnemyScope::at(LocationSet::Anywhere));

    let session = damaged(2, 2)
        .resolve(INV, &dsl::heal_enemy(nearest(), 1))
        .pick(OptionTarget::Enemy(SECOND));
    assert_eq!(healed(&session), [(SECOND, 1, 1)]);

    let session = damaged(2, 2).resolve(INV, &dsl::heal_enemy(nearest(), 0));
    session.assert_at_turn_menu(INV);
}

/// Which enemies such a choice offers is not modelled, so it is refused rather
/// than offering an enemy with nothing to heal.
#[test]
fn healing_a_chosen_enemy_is_rejected() {
    let reason = damaged(2, 2).assert_rejects(|s| {
        s.resolve(
            INV,
            &dsl::heal_enemy(EnemyTarget::chosen_at_your_location(), 1),
        )
    });
    assert!(reason.contains("choosing an enemy to heal"), "{reason}");
}
