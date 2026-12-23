//! Cellar (The Gathering location, 01114).
//!
//! ```text
//! Shroud: 4. Clues: 2. Victory 1.
//! Forced - After you enter the Cellar: Take 1 damage.
//! ```
//!
//! Forced-on-enter via the `EnteredLocation` dispatch path; the
//! controller binding is the entering investigator ("you"). Shroud /
//! Clues / Victory are location state, set as the location enters play.
//!
//! **Cell: the `after` cell of the `EnteredLocation` condition.** The printed
//! word is *"After"* — *"**Forced** - After you enter the Cellar: Take 1
//! damage."* — and `glossary/After.md` puts that *"immediately after the
//! specified timing point or triggering condition has fully resolved."* So the
//! entry is finished, with the investigator already at the Cellar, before the
//! damage lands. The ruling scopes *whose* entry counts, not when it lands:
//! *"The **Forced** ability triggers each time an investigator enters this
//! location."* (<https://arkhamdb.com/card/01114>).

use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorTarget};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the Cellar.
pub const CODE: CardCode = CardCode::from_static("01114");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Cellar's Forced "After you enter the Cellar: Take 1 damage."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredLocation,
        EventTiming::After,
        dsl::deal_damage(InvestigatorTarget::You, 1u8),
    )]
}
