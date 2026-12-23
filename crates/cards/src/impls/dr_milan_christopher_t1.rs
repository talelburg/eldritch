//! Dr. Milan Christopher (Seeker ally asset, 01033) as every taboo list has
//! him.
//!
//! The printed text:
//!
//! ```text
//! Ally. Miskatonic.
//! You get +1 [intellect].
//! [reaction] After you successfully investigate: Gain 1 resource.
//! ```
//!
//! What list 10 says of him (`data/arkhamdb-snapshot/taboos.json`):
//!
//! ```text
//! This card's [reaction] ability now reads: "After you successfully investigate, exhaust Dr. Milan Christopher..."
//! ```
//!
//! The list's *"..."* leaves the printed *": Gain 1 resource."* as the effect.
//! So *"exhaust Dr. Milan Christopher"* stands before the colon and is the
//! reaction's cost, paid as it initiates: exhausted, he can't pay it and is not
//! offered. His +1 intellect is another ability, which the list leaves alone, so
//! he gives it while exhausted too.
//!
//! **Cell: the `after` cell of the `SkillTestResolved` condition.** The list's
//! word is *"After"*, as the printed one is, and the ability is otherwise
//! [`dr_milan_christopher`]'s, whose module says why the cell opens when it
//! does.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, Cost};
use game_core::card_registry::CardRecord;

use crate::impls::dr_milan_christopher;

/// Dr. Milan Christopher 01033's code, on every taboo list.
pub const CODE: CardCode = CardCode::from_static("01033-t1");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// +1 intellect while in play, and "After you successfully investigate,
/// exhaust Dr. Milan Christopher: Gain 1 resource."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dr_milan_christopher::plus_one_intellect(),
        dr_milan_christopher::gain_a_resource().with_costs(vec![Cost::Exhaust]),
    ]
}
