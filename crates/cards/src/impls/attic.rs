//! Attic (The Gathering location, 01113).
//!
//! ```text
//! Shroud: 1. Clues: 2. Victory 1.
//! Forced - After you enter the Attic: Take 1 horror.
//! ```
//!
//! Forced-on-enter at the `EnteredLocation` condition, heard only on the
//! entered location's own card; the controller binding is the
//! entering investigator ("you"). The Victory 1 and Clues 2 are location
//! *state* set as the location enters play, not ability data — only the
//! Forced horror lives here.
//!
//! **Cell: the `after` cell of the `EnteredLocation` condition.** The printed
//! word is *"After"* — *"**Forced** - After you enter the Attic: Take 1
//! horror."* — and `glossary/After.md` puts that *"immediately after the
//! specified timing point or triggering condition has fully resolved."* So the
//! entry is finished, with the investigator already at the Attic, before the
//! horror lands. The ruling scopes *whose* entry counts, not when it lands:
//! *"The **Forced** ability triggers each time an investigator enters this
//! location."* (<https://arkhamdb.com/card/01113>).

use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorTarget};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the Attic.
pub const CODE: CardCode = CardCode::from_static("01113");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Attic's Forced "After you enter the Attic: Take 1 horror."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredLocation,
        EventTiming::After,
        dsl::deal_horror(InvestigatorTarget::You, 1u8),
    )]
}
