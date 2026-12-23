use std::sync::LazyLock;

use card_dsl::card_data::SkillKind;
use card_dsl::dsl::{self, ModifierScope, Stat};

use super::*;
use crate::card_registry::CardRegistry;
use crate::state::GameStateBuilder;
use crate::test_support::{self, MockRegistry, TEST_REGISTRIES};

fn with_probe_abilities(registry: MockRegistry) -> MockRegistry {
    registry
        .with_abilities("combat+1", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Combat,
                1,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("combat-5", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Combat,
                -5,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("maxhealth+2", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::MaxHealth,
                2,
                ModifierScope::WhileInPlay,
            ))]
        })
}

/// The unit-test registry (for `TEST_INV`'s printed capacity), with the
/// modifier probes' abilities.
fn fake_registry() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> =
        LazyLock::new(|| with_probe_abilities(MockRegistry::new()).build());
    *CARDS
}

/// Build a state holding investigator 1 (the modifier lookup reads
/// `state.investigators[inv.id].cards_in_play`, so the investigator
/// must be in the state, not merely passed by reference).
fn state_with(cards: &[&str], damage: u8) -> GameState {
    // combat 3, max_health() = 8 from the TEST_INV registry. Harm
    // accumulates on the investigator card.
    GameStateBuilder::new()
        .with_registries(TEST_REGISTRIES)
        .with_seat(
            test_support::seat(1)
                .harm(damage, 0)
                .in_play(cards.iter().copied()),
        )
        .build()
}

#[test]
fn base_value_when_no_modifier_is_registered() {
    let state = state_with(&[], 0);
    let inv = &state.investigators[&InvestigatorId(1)];
    assert_eq!(
        measure_value(
            &state,
            &test_support::TEST_REGISTRY,
            inv,
            PreyMeasure::Skill(SkillKind::Combat)
        ),
        3
    );
}

#[test]
fn folds_constant_skill_modifier() {
    let state = state_with(&["combat+1"], 0);
    let inv = &state.investigators[&InvestigatorId(1)];
    let reg = fake_registry();
    assert_eq!(
        measure_value(&state, reg, inv, PreyMeasure::Skill(SkillKind::Combat)),
        4
    );
}

#[test]
fn folds_max_health_modifier_into_remaining_health() {
    // max_health 8 − damage 1 + 2 = 9.
    let state = state_with(&["maxhealth+2"], 1);
    let inv = &state.investigators[&InvestigatorId(1)];
    let reg = fake_registry();
    assert_eq!(
        measure_value(&state, reg, inv, PreyMeasure::RemainingHealth),
        9
    );
}

#[test]
fn clamps_at_zero() {
    // combat 3 − 5 = −2, floored to 0 (RR p.15).
    let state = state_with(&["combat-5"], 0);
    let inv = &state.investigators[&InvestigatorId(1)];
    let reg = fake_registry();
    assert_eq!(
        measure_value(&state, reg, inv, PreyMeasure::Skill(SkillKind::Combat)),
        0
    );
}
