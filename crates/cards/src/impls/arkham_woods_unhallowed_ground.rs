//! Arkham Woods: Unhallowed Ground (The Devourer Below location, 01150).
//!
//! ```text
//! Shroud: 4. Clues: 1 per investigator.
//! Forced - After you enter this location: Test [willpower] (4). If you fail,
//!   take 1 horror and 1 damage.
//! ```
//!
//! The entering investigator is "you", as at the Attic 01113. The shroud and
//! clues are location state set as it enters play, so only the Forced ability
//! lives here. It has no rulings.
//!
//! The horror and the damage are one deal
//! ([`Effect::DealDamageAndHorror`](dsl::Effect::DealDamageAndHorror)).
//!
//! The ability says nothing about being entered during another skill test, as
//! by Survival Instinct 01081 or Elusive 01050. The engine has its test wait
//! then (`glossary/Nested_Skill_Tests.md`: *"instead the second skill test does
//! not initiate until the first skill test has finished resolving"*).
//!
//! **Cell: the `after` cell of the `EnteredLocation` condition.** The printed
//! word is *"After"*, and `glossary/After.md` puts that *"immediately after the
//! specified timing point or triggering condition has fully resolved."* So the
//! investigator is already at the location when the test is made.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorTarget};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Arkham Woods: Unhallowed Ground.
pub const CODE: CardCode = CardCode::from_static("01150");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Forced willpower (4) test on entering, whose failure deals 1 damage and
/// 1 horror.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredLocation,
        EventTiming::After,
        dsl::skill_test(
            SkillKind::Willpower,
            4,
            None,
            Some(dsl::deal_damage_and_horror(InvestigatorTarget::You, 1, 1)),
        ),
    )]
}
