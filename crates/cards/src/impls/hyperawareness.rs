//! Hyperawareness (Seeker asset, 01034).
//!
//! ```text
//! Talent.
//! [fast] Spend 1 resource: You get +1 [intellect] for this skill test.
//! [fast] Spend 1 resource: You get +1 [agility] for this skill test.
//! ```
//!
//! Two `[fast]` activated abilities, each paying 1 resource for a
//! `+1` push to the corresponding stat with
//! [`ModifierScope::ThisSkillTest`] scope. The DSL primitives that
//! make this expressible:
//!
//! - `Trigger::Activated { action_cost: 0 }` with no action designator
//!   — `[fast]` means no action cost.
//! - `Cost::Resources(1)` — the per-ability payment.
//! - `ModifierScope::ThisSkillTest` evaluator push path —
//!   records the modifier into [`GameState::recorded_modifiers`]
//!   for the next skill-test resolution to consume.
//!
//! [`GameState::recorded_modifiers`]: game_core::state::GameState::recorded_modifiers
//!
//! # Two abilities, two indices
//!
//! The intellect ability is at `ability_index: 0`; the agility
//! ability is at `ability_index: 1`. The order is significant — the
//! [`TurnAction::ActivateAbility`] action carries the index, so
//! tests and clients must pick the matching slot.
//!
//! [`TurnAction::ActivateAbility`]: game_core::engine::enumerate::TurnAction::ActivateAbility

use card_dsl::dsl::{self, Ability, Cost, ModifierScope, Stat};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01034");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Hyperawareness's two activated `[fast]` abilities.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        // Index 0: +1 intellect for this skill test.
        dsl::activated(
            0,
            vec![Cost::Resources(1)],
            dsl::modify(Stat::Intellect, 1, ModifierScope::ThisSkillTest),
        )
        .distinguished_as("+1 [intellect]"),
        // Index 1: +1 agility for this skill test.
        dsl::activated(
            0,
            vec![Cost::Resources(1)],
            dsl::modify(Stat::Agility, 1, ModifierScope::ThisSkillTest),
        )
        .distinguished_as("+1 [agility]"),
    ]
}
