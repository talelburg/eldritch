//! Mysterious Chanting (Hex treachery, 01171).
//!
//! ```text
//! Revelation - Place 2 doom on the nearest [[Cultist]] enemy. If there are no
//! [[Cultist]] enemies in play, search the encounter deck and discard pile for a
//! [[Cultist]] enemy and draw it. Shuffle the encounter deck.
//! ```
//!
//! The drawer does one or the other, by the ruling
//! (<https://arkhamdb.com/card/01171>): *"You either place 2 doom on an existing
//! **Cultist** enemy, or search for a new **Cultist** enemy of your choice, but
//! not both."* The *"choice"* is the drawer's, among the enemies the search
//! finds.
//!
//! **Only a search shuffles.** The last sentence is read as the end of the
//! search (`glossary/Search.md`: *"If an effect searches an entire deck, the deck
//! must be shuffled upon completion of the search."*), so placing doom leaves the
//! deck in its order. No source rules on the sentence itself.

use card_dsl::card_data::{CardCode, CardType};
use card_dsl::dsl::{self, Ability, CardFilter, EnemyScope, EnemyTarget, LocationSet};
use game_core::card_registry::CardRecord;

use crate::generated::traits::CULTIST;

/// `ArkhamDB` code for Mysterious Chanting.
pub const CODE: CardCode = CardCode::from_static("01171");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::if_else(
        dsl::there_is_an_enemy(cultists_in_play()),
        dsl::place_doom_on_enemy(EnemyTarget::Nearest(cultists_in_play()), 2u8),
        dsl::search_for_encounter_card(cultist_enemy()),
    ))]
}

/// *"\[\[Cultist\]\] enemies in play"*.
fn cultists_in_play() -> EnemyScope {
    EnemyScope::at(LocationSet::Anywhere).only(cultist_enemy())
}

/// *"a \[\[Cultist\]\] enemy"*.
fn cultist_enemy() -> CardFilter {
    CardFilter::with_trait(CULTIST).and_kind(CardType::Enemy)
}
