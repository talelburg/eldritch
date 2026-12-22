//! Bulletproof Vest (Neutral asset, 01094), 3 experience.
//!
//! ```text
//! Item. Armor.
//! Body. Health 4.
//! ```
//!
//! No text: the card is its Body slot and its 4 health, both printed metadata
//! the engine models, so `abilities()` is empty, as for Leather Coat 01072. No
//! rulings (`data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::Ability;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01094");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// No ability: the card is entirely its slot and its damage soak.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    Vec::new()
}
