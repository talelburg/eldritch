//! Leo De Luca (Rogue ally asset, 01054), 1 experience: the upgrade of 01048,
//! which prints the same text and costs 5 resources instead of 6.
//!
//! ```text
//! Leo De Luca. The Louisiana Lion.
//! Ally. Criminal.
//! You may take an additional action during your turn.
//! ```
//!
//! The constant [`leo_de_luca`](super::leo_de_luca) declares, whose module says
//! how the engine reads it. His ruling is the same too
//! (<https://arkhamdb.com/card/01054>): *"If Leo De Luca is discarded mid-turn,
//! you do not lose 1 action from your total pool of actions for the turn. If
//! you then play a second copy of the card, you gain a further additional
//! action."*
//!
//! Both versions are unique and share a title, so neither can be played while
//! the other is in play. `glossary/Unique.md`: *"A player cannot bring into play
//! a unique card if a copy of that card (by title) is already in play."* The
//! engine reads that, the Ally slot and the `health: 2, sanity: 2` soak off the
//! corpus metadata.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, InvestigatorConstant};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01054");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// *"You may take an additional action during your turn."*
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::controller(
        InvestigatorConstant::AdditionalAction { restriction: None },
    ))]
}
