//! Barricade (Seeker event, 01038).
//!
//! ```text
//! Insight. Tactic.
//! Attach to your location.
//! Non-Elite enemies cannot move into attached location.
//! Forced - When an investigator leaves attached location: Discard Barricade.
//! ```
//!
//! Three abilities on one card: `OnPlay` attaches the played event to the
//! controller's location (`Effect::AttachSelfToLocation` — one card, no
//! duplicate); a constant `LocationConstant::EnemyMovementBlocked` whose
//! exemption filter is the printed *"Non-Elite"* (inspected by enemy movement —
//! an enemy whose card lacks the Elite trait cannot move into the attached
//! location); and a `Forced` self-discard when an investigator leaves the
//! attached location (`EventPattern::LeftLocation` → `Effect::DiscardSelf`,
//! routed to the owner's player discard).
//!
//! **Cell: the `when` cell of the `LeftLocation` condition.** The printed word
//! is *"When"* — *"**Forced** - When an investigator leaves attached location:
//! Discard Barricade."* — and `glossary/When.md` pins that word to *"the moment
//! immediately after the specified timing point or triggering condition
//! initiates, but before its impact upon the game state resolves"*. The impact
//! of a departure is the investigator (and any enemy engaged with them)
//! arriving at the destination, so the discard resolves while they are still
//! standing on the attached location. `LeftLocation` is a coordinator-owned
//! condition, so its `when` cell runs before the departure lands.

use card_dsl::dsl::{
    self, Ability, CardFilter, ConstantEffect, EventPattern, EventTiming, LocationConstant,
};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

use crate::generated::traits::ELITE;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01038");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Attach-on-play, the constant non-Elite movement block, and the
/// leave-location forced self-discard.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::on_play(dsl::attach_self_to_location()),
        dsl::constant(ConstantEffect::Location(
            LocationConstant::EnemyMovementBlocked {
                exempt: Some(CardFilter::with_trait(ELITE)),
            },
        )),
        dsl::forced_on_event(
            EventPattern::LeftLocation,
            EventTiming::When,
            dsl::discard_self(),
        ),
    ]
}
