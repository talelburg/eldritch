//! Daisy's Tote Bag (Seeker signature asset, 01008).
//!
//! ```text
//! Daisy's Tote Bag.
//! Item.
//! Daisy Walker deck only.
//! You have 2 additional hand slots, which can only be used to hold [[Tome]] assets.
//! ```
//!
//! One constant: an [`InvestigatorConstant::AdditionalSlots`] granting a Tome-only
//! pool of two hand slots. The engine reads it off the card each time it
//! counts the investigator's slots, so the pool is gone the moment the bag
//! leaves play. The bag itself has no slot symbol, so it holds no slot. Its
//! ruling (<https://arkhamdb.com/card/01008>) is about signature cards in
//! deckbuilding only, and "Daisy Walker deck only." is a deckbuilding
//! restriction the engine does not police.

use card_dsl::card_data::{CardCode, CardType, Slot};
use card_dsl::dsl::{self, Ability, CardFilter, InvestigatorConstant};
use game_core::card_registry::CardRecord;

use crate::generated::traits::TOME;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01008");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The bag's one printed ability: *"You have 2 additional hand slots, which
/// can only be used to hold \[\[Tome\]\] assets."*
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::controller(
        InvestigatorConstant::AdditionalSlots {
            slot: Slot::Hand,
            count: 2,
            only: Some(CardFilter::with_trait(TOME).and_kind(CardType::Asset)),
        },
    ))]
}
