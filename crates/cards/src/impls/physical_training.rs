//! Physical Training (Guardian talent asset, 01017).
//!
//! ```text
//! Talent.
//! [fast] Spend 1 resource: You get +1 [willpower] for this skill test.
//! [fast] Spend 1 resource: You get +1 [combat] for this skill test.
//! ```
//!
//! Structurally identical to Hyperawareness (01034) — two `[fast]`
//! activated abilities, each paying 1 resource for a `+1` push to a stat
//! with [`ModifierScope::ThisSkillTest`] scope — only the stats differ
//! (willpower / combat here, intellect / agility there).
//!
//! # Two abilities, two indices
//!
//! The willpower ability is at `ability_index: 0`; the combat ability is
//! at `ability_index: 1`. The order is significant — the
//! [`TurnAction::ActivateAbility`] action carries the index, so tests
//! and clients must pick the matching slot.
//!
//! [`TurnAction::ActivateAbility`]: game_core::engine::enumerate::TurnAction::ActivateAbility

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, Cost, ModifierScope, Stat};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Physical Training (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01017");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Physical Training's two activated `[fast]` abilities.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        // Index 0: +1 willpower for this skill test.
        dsl::activated(
            0,
            vec![Cost::Resources(1)],
            dsl::modify(Stat::Willpower, 1, ModifierScope::ThisSkillTest),
        )
        .distinguished_as("+1 [willpower]"),
        // Index 1: +1 combat for this skill test.
        dsl::activated(
            0,
            vec![Cost::Resources(1)],
            dsl::modify(Stat::Combat, 1, ModifierScope::ThisSkillTest),
        )
        .distinguished_as("+1 [combat]"),
    ]
}
