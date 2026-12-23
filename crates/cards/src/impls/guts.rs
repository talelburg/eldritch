//! Guts (Neutral skill, 01089).
//!
//! ```text
//! Max 1 committed per skill test.
//! 2 willpower icons.
//! If this test is successful, draw 1 card.
//! ```
//!
//! The 2 willpower icons and the "Max 1 committed per skill test" cap are
//! printed metadata (`SkillIcons` + `CardKind::Skill.commit_limit`,
//! enforced at the commit window), not `abilities()`. `abilities()`
//! describes only the triggered effect: a success-gated result addition
//! that draws 1 card. No kind narrowing — it draws on **any**
//! successful test the card is committed to (unlike Deduction's
//! Investigate-only bonus).

use card_dsl::dsl::{self, Ability, InvestigatorTarget, TestOutcome};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01089");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On any successful test this is committed to, draw 1 card.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::adds_result(
        TestOutcome::Success,
        dsl::draw_cards(InvestigatorTarget::You, 1u8),
    )]
}
