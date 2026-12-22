//! Elder Sign Amulet (Neutral asset, 01095), 3 experience.
//!
//! ```text
//! Item. Relic.
//! Accessory. Sanity 4.
//! ```
//!
//! No text: the card is its Accessory slot and its 4 sanity, both printed
//! metadata the engine models, so `abilities()` is empty, as for Leather Coat
//! 01072. No rulings (`data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::Ability;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01095");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// No ability: the card is entirely its slot and its horror soak.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    Vec::new()
}
