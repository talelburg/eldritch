//! Emergency Cache (Neutral event, 01088).
//!
//! ```text
//! Gain 3 resources.
//! ```
//!
//! A plain `OnPlay` resource gain — the simplest player event.

use card_dsl::dsl::{self, Ability, InvestigatorTarget};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01088");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On play, gain 3 resources.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::gain_resources(
        InvestigatorTarget::You,
        3,
    ))]
}
