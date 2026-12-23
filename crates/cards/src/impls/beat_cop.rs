//! Beat Cop (Guardian ally asset, 01018).
//!
//! ```text
//! You get +1 [combat].
//! [fast] Discard Beat Cop: Deal 1 damage to an enemy at your location.
//! ```
//!
//! Two abilities: a constant `+1 [combat]` while in play, and a `[fast]`
//! zero-action ability whose cost discards the ally itself (`Cost::DiscardSelf`)
//! to deal 1 direct damage to a chosen enemy at the controller's location
//! (`Effect::DealDamageToEnemy` over the keystone's
//! `EnemyTarget::Chosen(At(your location))`). The activation
//! pre-cost check rejects when no enemy is there, so the discard is never
//! paid for nothing; 2+ enemies suspend for the controller's pick.
//!
//! The `health: 2, sanity: 2` soak the printed ally also carries is corpus
//! metadata; soak is engine-modeled from it, so there is nothing to declare in
//! `abilities()` (see `crates/cards/tests/integration/non_attack_soak.rs`).

use card_dsl::dsl::{self, Ability, Cost, EnemyTarget, ModifierScope, Stat};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Beat Cop (original-Core printing).
pub const CODE: CardCode = CardCode::from_static("01018");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Beat Cop's constant `+1 [combat]` and its `[fast]` discard-to-damage ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        // You get +1 [combat] (while in play).
        dsl::constant(dsl::modify(Stat::Combat, 1, ModifierScope::WhileInPlay)),
        // [fast] Discard Beat Cop: Deal 1 damage to an enemy at your location.
        dsl::activated(
            0,
            vec![Cost::DiscardSelf],
            dsl::deal_damage_to_enemy(EnemyTarget::chosen_at_your_location(), 1),
        ),
    ]
}
