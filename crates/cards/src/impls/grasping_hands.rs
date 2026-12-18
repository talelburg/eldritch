//! Grasping Hands (The Gathering treachery, 01162).
//!
//! ```text
//! Revelation - Test [agility] (3). For each point you fail by, take 1 damage.
//! ```
//!
//! Pure DSL: `Trigger::Revelation` → `Effect::SkillTest` whose `on_fail`
//! deals `Count(SkillTestFailedBy)` damage in a single `Deal`.

use card_dsl::card_data::SkillKind;
use card_dsl::dsl::{self, Ability, IntExpr, InvestigatorTarget, Quantity};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for Grasping Hands.
pub const CODE: CardCode = CardCode::from_static("01162");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::revelation(dsl::skill_test(
        SkillKind::Agility,
        3,
        None,
        Some(dsl::deal_damage(
            InvestigatorTarget::You,
            IntExpr::Count(Quantity::SkillTestFailedBy),
        )),
    ))]
}
