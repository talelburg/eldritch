//! Hot Streak (Rogue event, 01057), 4 experience.
//!
//! ```text
//! Fortune.
//! Gain 10 resources.
//! ```
//!
//! A plain `OnPlay` resource gain. No rulings
//! (`data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, InvestigatorTarget};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01057");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On play, gain 10 resources.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::gain_resources(
        InvestigatorTarget::You,
        10,
    ))]
}
