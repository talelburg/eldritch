//! Stray Cat (Survivor ally asset, 01076).
//!
//! ```text
//! [fast] Discard Stray Cat: Automatically evade a non-[[Elite]] enemy at your
//! location.
//! ```
//!
//! An **automatic evasion** (`GLOSSARY.md`): no skill test is made, so it is
//! not a *successful* evasion, but the enemy is evaded all the same, exhausted
//! if ready and its engagement broken. The 01076 ruling
//! (<https://arkhamdb.com/card/01076>): *"if an ability automatically evades 1
//! or more enemies, no skill test is made for the evasion attempt whatsoever.
//! Consequentially, because no skill test is made, it is not considered a
//! "successful" evasion."* It is the shared evade exit, so "after you evade"
//! reactions still fire (Pickpocketing 01046's ruling,
//! <https://arkhamdb.com/card/01046>).
//!
//! The target is any enemy at your location whose card is not Elite, engaged
//! or not — the other 01076 ruling: *"You can use Stray Cat to evade an enemy
//! that you're not engaged with."* It is typed
//! ([`Effect::AutoEvade`](card_dsl::dsl::Effect::AutoEvade) over a chosen
//! [`EnemyScope`] exempting Elite), so the activation's pre-cost check refuses
//! it when no such enemy is there, before the discard is paid, as Beat Cop
//! 01018's is. One candidate is evaded with no prompt; two or more ask.
//!
//! The `health: 1` soak the printed ally carries is corpus metadata, which the
//! engine models from it.

use card_dsl::dsl::{
    self, Ability, CardFilter, Choose, Cost, EnemyScope, EnemyTarget, LocationSet,
};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

use crate::generated::traits::ELITE;

/// `ArkhamDB` code for Stray Cat.
pub const CODE: CardCode = CardCode::from_static("01076");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Stray Cat's `[fast]` discard-to-evade ability.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated(
        0,
        vec![Cost::DiscardSelf],
        dsl::auto_evade(EnemyTarget::Chosen(Choose {
            scope: EnemyScope::at(LocationSet::Here).except(CardFilter::with_trait(ELITE)),
        })),
    )]
}
