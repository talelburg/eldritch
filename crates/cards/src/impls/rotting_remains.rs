//! Rotting Remains (The Gathering treachery, 01163).
//!
//! ```text
//! Revelation - Test [willpower] (3). For each point you fail by, take 1 horror.
//! ```
//!
//! Pure DSL: `Trigger::Revelation` → `Effect::SkillTest` whose `on_fail`
//! deals `Count(SkillTestFailedBy)` horror in a single `Deal`.

use card_dsl::card_data::SkillKind;
use card_dsl::dsl::{self, Ability, IntExpr, InvestigatorTarget, Quantity};
use game_core::card_registry::CardRecord;
use game_core::state::CardCode;

/// `ArkhamDB` code for Rotting Remains.
pub const CODE: CardCode = CardCode::from_static("01163");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    vec![dsl::revelation(dsl::skill_test(
        SkillKind::Willpower,
        3,
        None,
        Some(dsl::deal_horror(
            InvestigatorTarget::You,
            IntExpr::Count(Quantity::SkillTestFailedBy),
        )),
    ))]
}
