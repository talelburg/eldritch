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
//! # "While investigating"
//!
//! The bonus is qualified, so the constant carries the condition
//! `SkillTestKind(Investigate)`. Without it the +1 would reach every
//! intellect test, the Parlor 01115's Parley (*"Test \[intellect\]
//! (4)."*) among them. The engine answers it from the context the skill
//! is read in, so a value read outside a test leaves the bonus out even
//! while an investigation is running.

use card_dsl::dsl::{self, Ability, Condition, ModifierScope, SkillTestKind, Stat};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01030");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Magnifying Glass's +1 intellect while investigating constant ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::constant(dsl::modify(Stat::Intellect, 1, ModifierScope::WhileInPlay))
            .with_condition(Condition::SkillTestKind(SkillTestKind::Investigate)),
    ]
}
