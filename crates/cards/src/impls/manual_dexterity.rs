//! Manual Dexterity (Neutral skill, 01092).
//!
//! ```text
//! Max 1 committed per skill test.
//! 2 agility icons.
//! If this test is successful, draw 1 card.
//! ```
//!
//! Same shape as Guts 01089 (agility icons). Icons + the "Max 1 committed"
//! cap are printed metadata; `abilities()` is the
//! success-gated result-addition draw, firing on any successful
//! committed-to test.

use card_dsl::dsl::{self, Ability, InvestigatorTarget, TestOutcome};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01092");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// On any successful test this is committed to, draw 1 card.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::adds_result(
        TestOutcome::Success,
        dsl::draw_cards(InvestigatorTarget::You, 1u8),
    )]
}
