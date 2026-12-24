//! Acolyte (Humanoid Cultist enemy, 01169).
//!
//! ```text
//! Spawn - Any empty location.
//! Forced - After Acolyte enters play: Place 1 doom on it.
//! ```
//!
//! The spawn line is ingested into metadata by the pipeline; only the forced
//! ability is declared here.
//!
//! **Cell: the `after` cell of the `EnteredPlay` condition.** The printed word
//! is *"After"*, and the self-referential pattern hears only this enemy entering
//! play. Every spawn announces it, and so does a scenario's setup, as the ruling
//! requires (<https://arkhamdb.com/card/01169>):
//!
//! > Acolyte's **Forced** ability triggers during setup.
//!
//! *"it"* is this card, so the doom counts toward the agenda's threshold while
//! the Acolyte is in play and leaves play with it (`glossary/Doom.md`: *"Doom on
//! cards other than the agenda (such as enemies, allies, locations, etc.) counts
//! towards the amount of doom in play."*). The card prints no clause that lets
//! the placement advance the agenda, so the doom waits for Mythos step 1.3.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Acolyte.
pub const CODE: CardCode = CardCode::from_static("01169");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::forced_on_event(
        EventPattern::EnteredPlay,
        EventTiming::After,
        dsl::place_doom_on_this_card(1u8),
    )]
}
