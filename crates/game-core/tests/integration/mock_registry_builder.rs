//! [`MockRegistry`] — the builder for a test's mock card registry: layering
//! over a base, the shadow check, and per-lookup dispatch.
//!
//! The probe cards below are local to this file, per ADR 0016 — the builder
//! ships no named ones.

use std::ptr;
use std::sync::LazyLock;

use card_dsl::card_data::{CardCode, CardKind, CardMetadata, Class, SkillIcons};
use card_dsl::dsl::{self, Ability, ModifierScope, Stat};
use game_core::card_registry::{CardRegistry, NativeEffectFn, Playability};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};
use game_core::state::GameState;
use game_core::test_support::{self, MockRegistry, TEST_INV};

/// A probe card the built registry knows about.
const PROBE: &str = "_mrb_probe";
/// A probe location whose ability is printed on its reverse.
const BACK: &str = "_mrb_back";

const EFFECT_TAG: &str = "_mrb:effect";
const NUMBER_TAG: &str = "_mrb:number";
const CONDITION_TAG: &str = "_mrb:condition";

fn probe_metadata(code: &str) -> CardMetadata {
    CardMetadata {
        code: code.into(),
        name: format!("Probe {code}"),
        traits: vec![],
        text: None,
        back_name: None,
        back_text: None,
        pack_code: "_mock".to_owned(),
        weakness: None,
        is_unique: false,
        kind: CardKind::Asset {
            class: Class::Neutral,
            cost: Some(0),
            xp: None,
            slots: vec![],
            health: None,
            sanity: None,
            skill_icons: SkillIcons::default(),
            is_fast: false,
            deck_limit: 1,
            uses: None,
            play_only_during_turn: false,
        },
    }
}

fn front_ability() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::modify(
        Stat::Willpower,
        1,
        ModifierScope::WhileInPlay,
    ))]
}

fn back_ability() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::modify(
        Stat::Intellect,
        2,
        ModifierScope::WhileInPlay,
    ))]
}

fn probe_effect(_cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    EngineOutcome::Done
}

fn probe_condition(_state: &GameState, _cards: &CardRegistry, _ctx: &EvalContext) -> bool {
    false
}

fn probe_number(_state: &GameState, _cards: &CardRegistry, _ctx: &EvalContext) -> i8 {
    0
}

/// This file's mock, built once on first use.
fn registry() -> &'static CardRegistry {
    static CARDS: LazyLock<&'static CardRegistry> = LazyLock::new(|| {
        MockRegistry::new()
            .with_card(probe_metadata(PROBE))
            .with_abilities(PROBE, front_ability)
            .with_back_abilities(BACK, back_ability)
            .with_native_effect(EFFECT_TAG, probe_effect)
            .with_native_condition(CONDITION_TAG, probe_condition)
            .with_native_number(NUMBER_TAG, probe_number)
            .build()
    });
    *CARDS
}

#[test]
fn registered_card_metadata_resolves() {
    let meta = registry()
        .metadata_for(&CardCode::new(PROBE))
        .expect("probe is registered");
    assert_eq!(meta.code.as_str(), PROBE);
    assert_eq!(meta.name, format!("Probe {PROBE}"));
}

#[test]
fn unregistered_code_resolves_to_nothing() {
    let unknown = CardCode::new("_mrb_unknown");
    assert!(registry().metadata_for(&unknown).is_none());
    assert!(registry().abilities_for(&unknown).is_none());
    assert!(registry().back_abilities_for(&unknown).is_none());
}

/// `build` layers over `TEST_REGISTRY`, so a test that uses
/// `test_investigator` gets capacity lookups served without registering
/// `TEST_INV` itself.
#[test]
fn build_composes_the_test_investigator_lookup() {
    let meta = registry()
        .metadata_for(&CardCode::new(TEST_INV))
        .expect("TEST_INV is composed in by build");
    assert_eq!(meta.code.as_str(), TEST_INV);
}

/// And `TEST_REGISTRY` holds the terminal records, so an act/agenda deck ending in a
/// `terminal_code` card gets its reverse served.
#[test]
fn build_composes_the_terminal_card_abilities() {
    let abilities = registry()
        .abilities_for(&test_support::terminal_code(3))
        .expect("terminal cards are composed in");
    assert_eq!(abilities.len(), 2, "act-advanced and agenda-advanced");
}

#[test]
fn front_and_back_abilities_are_separate_slots() {
    let probe = CardCode::new(PROBE);
    let back = CardCode::new(BACK);
    assert_eq!(registry().abilities_for(&probe).map(<[_]>::len), Some(1));
    assert!(
        registry().back_abilities_for(&probe).is_none(),
        "a front-only probe must not leak into the reverse slot"
    );
    assert_eq!(
        registry().back_abilities_for(&back).map(<[_]>::len),
        Some(1)
    );
    assert!(
        registry().abilities_for(&back).is_none(),
        "a reverse-only probe must not leak into the front slot"
    );
}

#[test]
fn native_tags_dispatch_per_slot() {
    let served = registry()
        .native_effect_for(EFFECT_TAG)
        .expect("the tag is registered");
    assert!(
        ptr::fn_addr_eq(served, probe_effect as NativeEffectFn),
        "the registered effect itself comes back, not merely some effect"
    );
    assert!(registry().native_condition_for(EFFECT_TAG).is_none());
    assert!(registry().native_condition_for(CONDITION_TAG).is_some());
    assert!(registry().native_number_for(CONDITION_TAG).is_none());
    assert!(registry().native_number_for(NUMBER_TAG).is_some());
    assert!(registry().native_effect_for("_mrb:missing").is_none());
}

/// A mock layered over another serves its own probe and falls through to the
/// base's.
#[test]
fn a_mock_over_a_base_serves_both_layers() {
    let layered = MockRegistry::new()
        .with_card(probe_metadata("_mrb_upper"))
        .over(registry());
    assert!(layered.metadata_for(&CardCode::new("_mrb_upper")).is_some());
    assert!(layered.metadata_for(&CardCode::new(PROBE)).is_some());
    assert!(layered.abilities_for(&CardCode::new(PROBE)).is_some());
    assert!(layered.native_effect_for(EFFECT_TAG).is_some());
}

#[test]
#[should_panic(expected = "`TEST_INV`")]
fn re_registering_metadata_the_base_serves_panics_naming_the_code() {
    let _ = MockRegistry::new()
        .with_card(test_support::test_investigator_card(TEST_INV))
        .build();
}

#[test]
#[should_panic(expected = "`TEST_ASSET`")]
fn re_registering_a_record_the_base_has_panics_naming_the_code() {
    let _ = MockRegistry::new()
        .with_abilities(test_support::TEST_ASSET, front_ability)
        .build();
}

#[test]
#[should_panic(expected = "`_mrb:effect`")]
fn re_registering_a_native_tag_the_base_serves_panics_naming_the_tag() {
    let _ = MockRegistry::new()
        .with_native_effect(EFFECT_TAG, probe_effect)
        .over(registry());
}

/// The base holds `TEST_INV`'s metadata but no record, so a probe may give the
/// test investigator abilities.
#[test]
fn abilities_for_the_test_investigator_are_allowed() {
    let cards = MockRegistry::new()
        .with_abilities(TEST_INV, front_ability)
        .build();
    assert_eq!(
        cards
            .abilities_for(&CardCode::new(TEST_INV))
            .map(<[_]>::len),
        Some(1)
    );
    assert!(cards.metadata_for(&CardCode::new(TEST_INV)).is_some());
}

#[test]
fn a_has_record_registry_refuses_a_code_with_no_record() {
    let cards = MockRegistry::new()
        .with_abilities(PROBE, front_ability)
        .with_playability(Playability::HasRecord)
        .over(&CardRegistry::EMPTY);
    assert!(cards.is_playable(&CardCode::new(PROBE)));
    assert!(!cards.is_playable(&CardCode::new("_mrb_unrecorded")));
}

/// `HasRecord` counts a record in any layer, the base's included.
#[test]
fn a_has_record_registry_accepts_a_code_its_base_has_a_record_for() {
    let cards = MockRegistry::new()
        .with_playability(Playability::HasRecord)
        .build();
    assert!(cards.is_playable(&test_support::terminal_code(1)));
}

#[test]
fn an_any_code_registry_accepts_a_code_with_no_record() {
    assert!(MockRegistry::new()
        .with_playability(Playability::AnyCode)
        .build()
        .is_playable(&CardCode::new("_mrb_unrecorded")));
    assert!(
        registry().is_playable(&CardCode::new("_mrb_unrecorded")),
        "a mock accepts every code unless told otherwise"
    );
}

fn two_weaknesses() -> &'static [CardCode] {
    static POOL: LazyLock<Vec<CardCode>> =
        LazyLock::new(|| vec![CardCode::new("_mrb_weak_a"), CardCode::new("_mrb_weak_b")]);
    &POOL
}

#[test]
fn a_weakness_pool_set_through_the_builder_is_served() {
    let cards = MockRegistry::new()
        .with_weakness_pool(two_weaknesses)
        .build();
    assert_eq!(
        cards.weakness_pool(),
        [CardCode::new("_mrb_weak_a"), CardCode::new("_mrb_weak_b")]
    );
    assert!(
        registry().weakness_pool().is_empty(),
        "the default is empty"
    );
}
