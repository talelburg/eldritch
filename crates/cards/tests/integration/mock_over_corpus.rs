//! A `MockRegistry` layered over [`cards::TEST_REGISTRY`] puts a probe card
//! and the real corpus in one registry, with no composition function.
//!
//! The probe is local to this file, per ADR 0016.

use card_dsl::card_data::CardKind;
use card_dsl::dsl::{self, InvestigatorTarget};
use cards::impls::holy_rosary;
use cards::TEST_REGISTRY;
use game_core::state::CardCode;
use game_core::test_support::{test_card_metadata, MockRegistry, TEST_INV};

/// A probe treachery with one free `[action]`: gain 1 resource.
const PROBE: &str = "_moc_probe";

#[test]
fn a_mock_over_the_corpus_serves_a_real_card_and_a_probe() {
    let cards = MockRegistry::new()
        .with_card(test_card_metadata(
            PROBE,
            "Corpus Probe",
            CardKind::Treachery {
                surge: false,
                peril: false,
                quantity: 1,
            },
        ))
        .with_abilities(PROBE, || {
            vec![dsl::activated(
                0,
                vec![],
                dsl::gain_resources(InvestigatorTarget::You, 1),
            )]
        })
        .over(&TEST_REGISTRY);

    let rosary = CardCode::new(holy_rosary::CODE);
    assert_eq!(
        cards.metadata_for(&rosary).map(|meta| meta.code.as_str()),
        Some(holy_rosary::CODE),
        "the real card's metadata falls through to the corpus"
    );
    assert_eq!(
        cards
            .abilities_for(&rosary)
            .map(|abilities| abilities.len()),
        Some(holy_rosary::abilities().len()),
        "and so do its abilities"
    );

    let probe = CardCode::new(PROBE);
    assert_eq!(
        cards.metadata_for(&probe).map(|meta| meta.name.as_str()),
        Some("Corpus Probe")
    );
    assert_eq!(cards.abilities_for(&probe).map(|a| a.len()), Some(1));

    assert!(
        cards.metadata_for(&CardCode::new(TEST_INV)).is_some(),
        "game-core's test layer sits between the probe and the corpus"
    );
}

#[test]
#[should_panic(expected = "`01059`")] // `holy_rosary::CODE`; `should_panic` takes only a literal.
fn a_mock_over_the_corpus_cannot_re_register_a_real_card() {
    let _ = MockRegistry::new()
        .with_abilities(holy_rosary::CODE, Vec::new)
        .over(&TEST_REGISTRY);
}
