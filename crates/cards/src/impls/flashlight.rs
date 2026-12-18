//! Flashlight (neutral tool asset, 01087).
//!
//! ```text
//! Uses (3 supplies).
//! [action] Spend 1 supply: Investigate. Your location gets -2 shroud for
//!   this investigation.
//! ```
//!
//! One activated ability: an action paying 1 supply (`Cost::SpendUses`) to
//! Investigate the controller's location with its shroud reduced by 2 for
//! this investigation.
//!
//! **Designator: Investigate** — the bold word, which **performs the
//! investigation** carrying the `-2` as its `shroud_modifier`.
//! The modifier lowers the location *difficulty* (clamped at 0), not the
//! investigator's total, and the investigation is the same primary the basic
//! investigate action runs, so a success discovers a clue exactly as that does.
//!
//! **Investigate** is not on the attack-of-opportunity exempt list
//! (`glossary/Attack_of_Opportunity.md` names only **fight**, **evade**,
//! **parley** and **resign**), so activating this `[action]` while engaged with
//! a ready enemy provokes one — again exactly as the basic action does
//! (`crates/cards/tests/integration/activate_ability_aoo.rs`).
//!
//! The `Uses (3 supplies)` pool is corpus metadata (`CardKind::Asset.uses`,
//! pipeline-parsed with `discard_when_empty: false` — Flashlight's printed
//! text has no depletion-discard clause, so it stays in play at 0 supplies,
//! unlike First Aid). `abilities()` declares only the action.

use card_dsl::card_data::UseKind;
use card_dsl::dsl::{self, Ability, Cost};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for Flashlight (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01087");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Flashlight's `[action] Spend 1 supply: Investigate with -2 shroud` ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::activated_as(
        dsl::investigate(-2i8),
        1,
        vec![Cost::SpendUses {
            kind: UseKind::Supplies,
            count: 1,
        }],
        dsl::seq([]),
    )]
}
