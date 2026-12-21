//! [`MockRegistry::build`]: a mock card registry as a value a test names.
//! Everything the fixtures resolve comes from the built value.
//!
//! The probe card below is local to this file, per ADR 0016.

use std::sync::LazyLock;

use card_dsl::card_data::{CardKind, CardMetadata, Class, Skills};
use game_core::engine::Registries;
use game_core::scenario::ScenarioRegistry;
use game_core::state::{GameStateBuilder, InvestigatorId};
use game_core::test_support::{seat, MockRegistry, TEST_INV};

/// An investigator card only the built mock knows.
const PROBE_INV: &str = "_mrv_inv";

const PROBE_SKILLS: Skills = Skills {
    willpower: 1,
    intellect: 6,
    combat: 2,
    agility: 3,
};

/// This file's mock, built once on first use.
fn registries() -> Registries {
    static REGISTRIES: LazyLock<Registries> = LazyLock::new(|| Registries {
        cards: MockRegistry::new()
            .with_card(CardMetadata {
                code: PROBE_INV.into(),
                name: "Value Probe".to_owned(),
                traits: vec![],
                text: None,
                back_name: None,
                back_text: None,
                pack_code: "_mock".to_owned(),
                weakness: None,
                is_unique: false,
                kind: CardKind::Investigator {
                    class: Class::Neutral,
                    skills: PROBE_SKILLS,
                    health: 7,
                    sanity: 7,
                },
            })
            .build(),
        scenarios: &ScenarioRegistry::EMPTY,
    });
    *REGISTRIES
}

#[test]
fn a_built_mock_serves_its_cards_without_being_installed() {
    let state = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).as_card(PROBE_INV))
        .build();
    assert_eq!(state.investigators[&InvestigatorId(1)].skills, PROBE_SKILLS);
}

#[test]
fn a_built_mock_composes_the_standard_test_investigator() {
    let state = GameStateBuilder::new()
        .with_registries(registries())
        .with_seat(seat(1).as_card(TEST_INV))
        .build();
    assert_eq!(
        state.investigators[&InvestigatorId(1)].name,
        "Test Investigator"
    );
}

/// A mock is a value, not a process-wide slot: two built in one process each
/// serve their own probe and not the other's.
#[test]
fn two_mocks_in_one_process_each_serve_their_own_probe() {
    let first = registries().cards;
    let second = MockRegistry::new()
        .with_card(CardMetadata {
            code: "_mrv_other".into(),
            name: "Other Probe".to_owned(),
            ..first
                .metadata_for(&PROBE_INV.into())
                .expect("the first mock serves its probe")
                .clone()
        })
        .build();
    assert!(first.metadata_for(&"_mrv_other".into()).is_none());
    assert!(second.metadata_for(&PROBE_INV.into()).is_none());
    assert_eq!(
        second
            .metadata_for(&"_mrv_other".into())
            .map(|meta| meta.name.as_str()),
        Some("Other Probe")
    );
}
