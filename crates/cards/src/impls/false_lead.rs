//! False Lead (The Midnight Masks treachery, 01136).
//!
//! ```text
//! Revelation - If you have no clues, False Lead gains surge. If you have 1 or
//!   more clues, test [intellect] (4). For each point you fail by, place 1 of
//!   your clues on your location.
//! ```
//!
//! **The two sentences are one branch**, [`if_else`](dsl::if_else) on having no
//! clues: no investigator meets both conditions or neither.
//!
//! **Surge comes from the Revelation**, not from a printed keyword, so Ward of
//! Protection 01065's *"Cancel that card's revelation effect"* stops it too. The
//! next card is drawn once this one has resolved (`glossary/Surge.md`: *"After
//! drawing and resolving an encounter with the surge keyword, …"*).
//!
//! **The clues are placed together.** `glossary/For_Each_Or_For_Every.md`: *"If
//! such an effect can be calculated and resolved simultaneously, it should be
//! resolved (and may be canceled, ignored, or prevented) as a single cumulative
//! effect."* An investigator who fails by more than the clues they have places
//! them all.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{self, Ability, CmpOp, Condition, IntExpr, Quantity};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for False Lead.
pub const CODE: CardCode = CardCode::from_static("01136");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Revelation: surge with no clues, otherwise the intellect (4) test whose
/// failure puts a clue back for each point.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::if_else(
        Condition::Compare {
            quantity: Quantity::CluesOnController,
            op: CmpOp::Eq,
            value: 0,
        },
        dsl::gain_surge(),
        dsl::skill_test(
            SkillKind::Intellect,
            4,
            None,
            Some(dsl::place_clues(IntExpr::Count(
                Quantity::SkillTestFailedBy,
            ))),
        ),
    ))]
}
