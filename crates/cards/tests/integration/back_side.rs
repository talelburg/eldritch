//! Integration: double-sided cards carry their reverse side
//! (`back_name`/`back_text`) through the pipeline into the corpus, against the
//! real `cards` corpus.

use cards::impls::{machete, parlor, whats_going_on};
use cards::TEST_REGISTRIES;
use game_core::state::CardCode;

/// Agenda 01105 ("What's Going On?!") flips to "A Lapse in Time", whose
/// reverse text starts the discard/horror choice. Confirms both back fields
/// survive ingestion.
#[test]
fn agenda_01105_carries_its_reverse() {
    let reg = TEST_REGISTRIES.cards;
    let m = reg
        .metadata_for(&CardCode::new(whats_going_on::CODE))
        .expect("01105 metadata");
    assert_eq!(m.back_name.as_deref(), Some("A Lapse in Time"));
    assert!(
        m.back_text
            .as_deref()
            .unwrap_or_default()
            .contains("discard"),
        "01105 back_text should mention discarding: {:?}",
        m.back_text
    );
}

/// A single-sided player card (Machete 01020, an asset) has no reverse.
/// (Investigator cards like 01001 *do* carry `back_text` — their
/// deckbuilding block — so they aren't the right negative case here.)
#[test]
fn single_sided_card_has_no_reverse() {
    let reg = TEST_REGISTRIES.cards;
    let m = reg
        .metadata_for(&CardCode::new(machete::CODE))
        .expect("01020 metadata");
    assert_eq!(m.back_name, None);
    assert_eq!(m.back_text, None);
}

/// The Parlor 01115 is a **location** with a reverse, and the only card in the
/// corpus whose back declares abilities. Its `back_text` is what
/// `parlor::back_abilities()` implements, so the two must not drift: this pins
/// the printed sentence the barrier is derived from.
#[test]
fn location_01115_carries_its_barrier_reverse() {
    let reg = TEST_REGISTRIES.cards;
    let m = reg
        .metadata_for(&CardCode::new(parlor::CODE))
        .expect("01115 metadata");
    assert_eq!(
        m.back_text.as_deref(),
        Some(
            "The entrance to the Parlor is blocked by a darkly glowing unfathomable barrier. \
             You cannot move into the Parlor."
        ),
        "the barrier text, verbatim from data/arkhamdb-snapshot/pack/core/core_encounter.json",
    );
    assert!(
        reg.back_abilities_for(&CardCode::new(parlor::CODE))
            .is_some(),
        "and the back is implemented — it is the one card that reads this registry lookup",
    );
}
