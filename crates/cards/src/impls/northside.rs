//! Northside (Night of the Zealot location, 01134).
//!
//! ```text
//! Shroud: 3. Clues: 2 per investigator. Victory 1.
//! [action] Spend 5 resources: Gain 2 clues from the token pool. (Group limit
//!   once per game.)
//! ```
//!
//! **Gaining these clues is no discovery**, because they come from the token
//! pool. `glossary/Clues.md`: *"If an investigator discovers a clue, he or she
//! takes the clue from the location"*. So Cover Up 01007 is not offered, and
//! Northside's own clues stay where they are.
//!
//! *"(Group limit once per game.)"* is a [`UsageLimit`] with
//! [`LimitScope::Group`]: *"no other investigator may trigger that ability
//! during that game"* (`glossary/Limits_and_Maximums.md`). The shroud, clues
//! and victory are location state set as it enters play, not ability data.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, Cost, InvestigatorTarget, LimitScope, UsageLimit, UsagePeriod};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Northside.
pub const CODE: CardCode = CardCode::from_static("01134");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The `[action]` that turns 5 resources into 2 clues, once per game for the
/// whole group.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated(
        1,
        vec![Cost::Resources(5)],
        dsl::gain_clues(InvestigatorTarget::You, 2),
    )
    .with_usage_limit(UsageLimit {
        count: 1,
        period: UsagePeriod::Game,
        scope: LimitScope::Group,
    })]
}
