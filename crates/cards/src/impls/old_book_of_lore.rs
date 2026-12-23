//! Old Book of Lore (Seeker item asset, 01031).
//!
//! ```text
//! Item. Tome.
//! [action] Exhaust Old Book of Lore: Choose an investigator at your
//!   location. That investigator searches the top 3 cards of his or her deck
//!   for a card, draws it, and shuffles the remaining cards into his or her
//!   deck.
//! ```
//!
//! One `[action]` ability with an exhaust cost: an
//! [`Effect::SearchDeck`](card_dsl::dsl::Effect::SearchDeck) over the top 3 of
//! a chosen co-located investigator's deck, no filter. "draws it" is modeled as
//! a move to hand (the search primitive's destination); the search shuffles on
//! completion. In solo with one investigator the target auto-binds.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, Cost, InvestigatorTarget, SearchScope};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01031");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// `[action]`, exhaust: a chosen co-located investigator searches the top 3 of
/// their deck for a card, takes it, and shuffles.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated(
        1,
        vec![Cost::Exhaust],
        dsl::search_deck(
            InvestigatorTarget::chosen_at_your_location(),
            SearchScope::Top(3),
            None,
        ),
    )]
}
