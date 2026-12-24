//! Wizard of the Order (Humanoid Cultist enemy, 01170).
//!
//! ```text
//! Spawn - Any empty location.
//! Retaliate.
//! Forced - At the end of the mythos phase: Place 1 doom on Wizard of the Order.
//! ```
//!
//! The spawn line and `Retaliate` are ingested into metadata by the pipeline;
//! only the forced ability is declared here. The card has no rulings
//! (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! **Cell: the `at` cell of the `PhaseEnded` condition**, for the Mythos phase:
//! the printed words are *"At the end of the mythos phase"*. That is step 1.5,
//! after the threshold check at step 1.3, so this doom first counts in the next
//! round's check (`glossary/Doom.md`: *"Unless a card otherwise specifies that
//! it can advance the agenda, this is the only time at which the agenda can
//! advance."*). It leaves play with the Wizard.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, Phase};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Wizard of the Order.
pub const CODE: CardCode = CardCode::from_static("01170");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::PhaseEnded {
            phase: Phase::Mythos,
        },
        EventTiming::At,
        dsl::place_doom_on_this_card(1u8),
    )]
}
