//! .45 Automatic (Guardian firearm asset, 01016).
//!
//! ```text
//! Uses (4 ammo).
//! [action] Spend 1 ammo: Fight. You get +1 [combat] for this attack.
//! This attack deals +1 damage.
//! ```
//!
//! **Designator: Fight** — the bold word, which **performs the attack**
//! carrying the ability's `+1 [combat]` and `+1` damage, and which is
//! what exempts the activation from attacks of opportunity.
//!
//! The same shape as Roland's .38 Special (01006), only simpler: a flat
//! `+1` combat modifier instead of the clue-conditional `+1/+3`. Ammo (4)
//! comes from the corpus (`CardKind::Asset.uses`, pipeline-parsed); the
//! ability spends 1 per use via `Cost::SpendUses` and deals `1 + 1` damage on
//! success.

use card_dsl::card_data::UseKind;
use card_dsl::dsl::{self, Ability, Cost};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for the .45 Automatic (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01016");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::activated_as(
        dsl::fight(1u8, 1u8),
        1,
        vec![Cost::SpendUses {
            kind: UseKind::Ammo,
            count: 1,
        }],
        dsl::seq([]),
    )]
}
