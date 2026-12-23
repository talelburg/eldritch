//! Cryptic Research (Seeker event, 01043), 4 experience.
//!
//! ```text
//! Insight.
//! Fast. Play only during your turn.
//! Choose an investigator at your location. That investigator draws 3 cards.
//! ```
//!
//! One draw of 3, for a chosen co-located investigator. The 3 cards are drawn
//! together, so a weakness among them resolves once all are in hand, and the
//! investigator who drew them orders several
//! (`data/official-faq/Frequently_Asked_Questions.md`: *"once all of the cards
//! have been drawn, you must resolve all Revelation abilities on those cards
//! (in an order of your choosing)."*).
//!
//! *"Fast. Play only during your turn."* is corpus metadata. No rulings
//! (`data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, InvestigatorTarget};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01043");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On play, a chosen investigator at your location draws 3 cards.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::on_play(dsl::draw_cards(
        InvestigatorTarget::chosen_at_your_location(),
        3u8,
    ))]
}
