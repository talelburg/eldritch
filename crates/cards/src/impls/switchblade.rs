//! Switchblade (Rogue melee weapon asset, 01044).
//!
//! ```text
//! Fast.
//! [action]: Fight. If you succeed by 2 or more, this attack deals +1 damage.
//! ```
//!
//! No rulings (`data/arkhamdb-faq/no-rulings.txt`).
//!
//! **Designator: Fight** — the bold word, which **performs the attack** and
//! carries its conditional `+1` damage. There is no combat modifier.
//!
//! The margin is [`Quantity::SkillTestSucceededBy`], which the Fight follow-up
//! binds when it evaluates `extra_damage` at RR ST.7, the moment the attack's
//! damage is determined. A card committed to the test after the ability was
//! activated therefore counts towards it.
//!
//! *"Fast."* is printed metadata (`is_fast`), which the play gate reads; it is
//! not an ability here.
//!
//! [`Quantity::SkillTestSucceededBy`]: card_dsl::dsl::Quantity::SkillTestSucceededBy

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, IntExpr};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Switchblade (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01044");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Switchblade's one printed ability: *"\[action\]: **Fight.** If you succeed
/// by 2 or more, this attack deals +1 damage."*
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated_as(
        dsl::fight(0u8, IntExpr::cond(dsl::succeeded_by(2), 1, 0)),
        1,
        vec![],
        dsl::seq([]),
    )]
}
