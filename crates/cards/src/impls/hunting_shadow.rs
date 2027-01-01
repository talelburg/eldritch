//! Hunting Shadow (The Midnight Masks treachery, 01135).
//!
//! ```text
//! Peril.
//! Revelation - You must either (choose one): Spend 1 clue or take 2 damage.
//! ```
//!
//! **The clue is offered only to an investigator who can spend one.**
//! `glossary/Must.md`: *"If an investigator is instructed that he or she "must"
//! choose among multiple options, the investigator is compelled to choose an
//! option that has the potential to change the game state."*
//! [`choose_one`](dsl::choose_one) drops a branch that can do nothing, so with
//! no clues the damage is taken and nothing is asked.
//!
//! Peril is a printed keyword the engine reads off the card's metadata.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, InvestigatorTarget};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Hunting Shadow.
pub const CODE: CardCode = CardCode::from_static("01135");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Revelation's choice between spending 1 clue and taking 2 damage.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::choose_one([
        ("Spend 1 clue", dsl::spend_clues(1)),
        (
            "Take 2 damage",
            dsl::deal_damage(InvestigatorTarget::You, 2u8),
        ),
    ]))]
}
