//! Magnifying Glass (Seeker asset, 01030).
//!
//! ```text
//! Hand. Item. Tool.
//! Fast.
//! You get +1 [intellect] while investigating.
//! ```
//!
//! # Fast
//!
//! The "Fast" keyword means the card costs no action to play. This is
//! a play-cost concern, not a DSL concern: the corpus carries a
//! card-level `is_fast` flag (pipeline-parsed) and the play path
//! consumes it — fast plays skip the action charge and are offered in
//! fast-play windows (`play_card` / `enumerate_fast_plays` in
//! `game-core`).
//!
//! # Why `WhileInPlayDuring`, not `WhileInPlay`
//!
//! The bonus is qualified ("while investigating"). A bare
//! `Modify(Intellect, +1, WhileInPlay)` would add +1 to every
//! intellect test — including treacheries that test intellect to
//! resist (Frozen in Fear, Crypt Chill, …) — which is wrong per the
//! rules. `WhileInPlayDuring(SkillTestKind::Investigate)` gates
//! the contribution to the Investigate action's intellect test.

use card_dsl::dsl::{self, Ability, ModifierScope, SkillTestKind, Stat};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01030");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Magnifying Glass's +1 intellect while investigating constant ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::constant(dsl::modify(
        Stat::Intellect,
        1,
        ModifierScope::WhileInPlayDuring(SkillTestKind::Investigate),
    ))]
}
