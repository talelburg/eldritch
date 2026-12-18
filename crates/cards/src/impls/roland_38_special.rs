//! Roland's .38 Special (Roland Banks signature asset, 01006).
//!
//! ```text
//! Roland Banks deck only.
//! Uses (4 ammo).
//! [action] Spend 1 ammo: Fight. You get +1 [combat] for this attack
//! (if there are 1 or more clues on your location, you get +3 [combat],
//! instead). This attack deals +1 damage.
//! ```
//!
//! **Designator: Fight** — the bold word, which **performs the attack**
//! carrying the ability's combat modifier and its `+1` damage, and which
//! is what exempts the activation from attacks of opportunity.
//!
//! Ammo (4) comes from the corpus (`CardKind::Asset.uses`, pipeline-
//! parsed); the ability spends 1 per use via `Cost::SpendUses`. The combat
//! modifier is `+3` when the investigator's location holds a clue and `+1`
//! otherwise (`IntExpr::cond` over
//! `Condition::Compare { CluesAtControllerLocation, Gt, 0 }`), and the attack
//! deals `1 + 1` damage on success.

use card_dsl::card_data::UseKind;
use card_dsl::dsl::{self, Ability, CmpOp, Condition, Cost, IntExpr, Quantity};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for Roland's .38 Special.
pub const CODE: CardCode = CardCode::from_static("01006");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::activated_as(
        dsl::fight(
            IntExpr::cond(
                Condition::Compare {
                    quantity: Quantity::CluesAtControllerLocation,
                    op: CmpOp::Gt,
                    value: 0,
                },
                3,
                1,
            ),
            1u8,
        ),
        1,
        vec![Cost::SpendUses {
            kind: UseKind::Ammo,
            count: 1,
        }],
        dsl::seq([]),
    )]
}
