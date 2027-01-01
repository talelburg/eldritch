//! Victoria Devereux (enemy, 01140).
//!
//! ```text
//! Spawn - Northside.
//! [action] Spend 5 resources: Parley. Add Victoria Devereux to the victory display.
//! Victory 1.
//! ```
//!
//! The spawn line and the Victory value are metadata the pipeline ingests. Only
//! the Parley is declared here.
//!
//! **Adding her to the victory display is not defeating her.** Ruling
//! (<https://arkhamdb.com/card/01140>): *"Using the **Parley** ability to add
//! this enemy to your victory display does not count as defeating this enemy
//! (for purposes of Roland's ability, Evidence!, etc)."* Her other ruling needs
//! nothing here: *"Defeating this enemy as normal will also add it to your
//! victory display."*

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{self, Ability, ActionDesignator, Cost, EnemyTarget};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Victoria Devereux.
pub const CODE: CardCode = CardCode::from_static("01140");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::activated_as(
        ActionDesignator::Parley,
        1,
        vec![Cost::Resources(5)],
        dsl::add_enemy_to_victory_display(EnemyTarget::ThisEnemy),
    )]
}
