//! Knife (neutral melee weapon asset, 01086).
//!
//! ```text
//! [action]: Fight. You get +1 [combat] for this attack.
//! [action] Discard Knife: Fight. You get +2 [combat] for this attack.
//!   This attack deals +1 damage.
//! ```
//!
//! **Designator: Fight**, on both abilities — the bold word that **performs**
//! each attack carrying that ability's modification, and which is what
//! exempts either activation from attacks of opportunity.
//!
//! Two `[action]` Fight abilities, both pure compositions of existing
//! primitives:
//!
//! - **Ability 0** — a bare `[action]` Fight (no cost) with a `+1` combat
//!   modifier, dealing the base `1` damage (`extra_damage: 0`). The same
//!   shape as [`machete`](super::machete) minus the bonus damage.
//! - **Ability 1** — discards Knife itself ([`Cost::DiscardSelf`]) for
//!   a `+2` combat modifier and `+1` damage, dealing `1 + 1` on success.
//!
//! Both target a co-located enemy, engaged or not (choice-resolved when
//! several are present), and reject when no
//! eligible target exists **before** any cost is paid — so ability 1's
//! discard is never spent for nothing. The two are printed abilities 0 and 1;
//! an activation names one by its **ability address**
//! (`AbilityAddress::Printed`), which `resolve_activated_ability` re-derives
//! against the card's abilities in effect, rejecting any non-`Activated`
//! trigger.

use card_dsl::dsl::{self, Ability, Cost};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Knife (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01086");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Knife's two `[action]` Fight abilities: the basic `+1 [combat]` fight and
/// the discard-self `+2 [combat]` / `+1` damage fight.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        // [action]: Fight. You get +1 [combat] for this attack.
        dsl::activated_as(dsl::fight(1u8, 0u8), 1, vec![], dsl::seq([]))
            .distinguished_as("+1 [combat]"),
        // [action] Discard Knife: Fight. You get +2 [combat] for this attack.
        // This attack deals +1 damage.
        dsl::activated_as(
            dsl::fight(2u8, 1u8),
            1,
            vec![Cost::DiscardSelf],
            dsl::seq([]),
        )
        .distinguished_as("Discard Knife"),
    ]
}
