//! Downtown (First Bank of Arkham) (Night of the Zealot location, 01130).
//!
//! ```text
//! Shroud: 3. Clues: 1.
//! [action]: Gain 3 resources. (Limit once per game.)
//! ```
//!
//! *"(Limit once per game.)"* is a [`UsageLimit`] with [`UsagePeriod::Game`],
//! and it is each investigator's own: *"Unless stated otherwise, limits are
//! player specific."* (`glossary/Limits_and_Maximums.md`). The shroud and clues
//! are location state set as it enters play, not ability data. The other
//! Downtown is Arkham Asylum 01131, a different card.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, InvestigatorTarget, LimitScope, UsageLimit, UsagePeriod};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Downtown (First Bank of Arkham).
pub const CODE: CardCode = CardCode::from_static("01130");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The `[action]` that gains 3 resources, once per game for each investigator.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::activated(1, vec![], dsl::gain_resources(InvestigatorTarget::You, 3),)
            .with_usage_limit(UsageLimit {
                count: 1,
                period: UsagePeriod::Game,
                scope: LimitScope::Player,
            })
    ]
}
