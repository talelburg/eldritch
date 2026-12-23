use std::sync::LazyLock;

use super::*;
use crate::test_support::MockRegistry;

/// The probe codes' abilities, a small hardcoded set. Keeps the
/// constant-modifier query tests isolated from the cards crate.
fn with_probe_abilities(registry: MockRegistry) -> MockRegistry {
    registry
        .with_abilities("willpower-plus-1", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                1,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("intellect-plus-2", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Intellect,
                2,
                ModifierScope::WhileInPlay,
            ))]
        })
        // A standalone fake investigator card carrying a constant +2
        // willpower, which proves the `controlled_card_instances()` scan sums
        // the investigator card as well as `cards_in_play`.
        .with_abilities("inv-willpower-plus-2", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                2,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("intellect-plus-1-while-investigating", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Intellect,
                1,
                ModifierScope::WhileInPlayDuring(SkillTestKind::Investigate),
            ))]
        })
        .with_abilities("willpower-plus-1-this-test-only", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                1,
                ModifierScope::ThisSkillTest,
            ))]
        })
        .with_abilities("willpower-minus-1", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Willpower,
                -1,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("non-constant-willpower", || {
            dsl::abilities![dsl::on_play(dsl::modify(
                Stat::Willpower,
                5,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("max-health-plus-1", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::MaxHealth,
                1,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("shroud-plus-2", || {
            dsl::abilities![dsl::constant(dsl::modify(
                Stat::Shroud,
                2,
                ModifierScope::WhileInPlay,
            ))]
        })
        .with_abilities("cannot-play-assets", || {
            dsl::abilities![dsl::constant(dsl::restrict(Restriction::CannotPlay(
                CardType::Asset,
            )))]
        })
        .with_abilities("frozen-surcharge", || {
            dsl::abilities![dsl::constant(dsl::restrict(Restriction::ExtraActionCost {
                actions: vec![ActionClass::Move, ActionClass::Fight, ActionClass::Evade],
                first_each_round: true,
            }))]
        })
}

/// The probes over a registry that knows nothing else.
fn fake_registry() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> =
        LazyLock::new(|| with_probe_abilities(MockRegistry::new()).over(&CardRegistry::EMPTY));
    *CARDS
}

#[test]
fn play_is_prohibited_matches_only_the_forbidden_type() {
    let state = state_with_cards_in_play(&["cannot-play-assets"]);
    let reg = fake_registry();
    assert!(play_is_prohibited(&state, reg, INV, CardType::Asset));
    assert!(!play_is_prohibited(&state, reg, INV, CardType::Event));
}

#[test]
fn surcharge_charges_first_matching_action_then_not_again_until_reset() {
    let mut state = state_with_cards_in_play(&["frozen-surcharge"]);
    let reg = fake_registry();

    // First move this round: +1, and the source to mark.
    let (extra, to_mark) = pending_action_surcharge(&state, reg, INV, ActionClass::Move);
    assert_eq!(extra, 1);
    let frozen = state.in_play(INV, "frozen-surcharge");
    assert_eq!(to_mark, vec![frozen]);

    // Mark it spent (what the action handler does on commit).
    state
        .investigators
        .get_mut(&INV)
        .unwrap()
        .action_surcharge_spent_this_round
        .insert(frozen);

    // Second matching action this round: no surcharge.
    let (extra, to_mark) = pending_action_surcharge(&state, reg, INV, ActionClass::Fight);
    assert_eq!(extra, 0);
    assert!(to_mark.is_empty());

    // New round reset → charges again.
    state
        .investigators
        .get_mut(&INV)
        .unwrap()
        .action_surcharge_spent_this_round
        .clear();
    let (extra, _) = pending_action_surcharge(&state, reg, INV, ActionClass::Evade);
    assert_eq!(extra, 1);
}

#[test]
fn surcharge_two_sources_each_charge_the_first_action() {
    let state = state_with_cards_in_play(&["frozen-surcharge", "frozen-surcharge"]);
    let reg = fake_registry();
    let (extra, to_mark) = pending_action_surcharge(&state, reg, INV, ActionClass::Move);
    assert_eq!(
        extra, 2,
        "two Frozen in Fear each surcharge the first action"
    );
    let both: Vec<_> = state.investigators[&INV]
        .cards_in_play
        .iter()
        .map(|card| card.instance_id)
        .collect();
    assert_eq!(to_mark, both, "each Frozen in Fear in play, in order");
}

#[test]
fn play_is_prohibited_false_with_no_restriction() {
    let state = state_with_cards_in_play(&["willpower-plus-1"]);
    let reg = fake_registry();
    assert!(!play_is_prohibited(&state, reg, INV, CardType::Asset));
}
