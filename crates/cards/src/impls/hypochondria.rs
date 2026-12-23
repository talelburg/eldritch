//! Hypochondria (basic weakness treachery, 01100).
//!
//! ```text
//! Revelation - Add Hypochondria to your threat area.
//! Forced - After you take 1 or more damage: Take 1 direct horror.
//! [action] [action]: Discard Hypochondria.
//! ```
//!
//! The mirror of Psychosis 01099, with damage and horror swapped. Rulings
//! (<https://arkhamdb.com/card/01100>): *"Any investigator at the same location
//! as the investigator with Hypochondria in their threat area may trigger the
//! \[action\]\[action\] to discard Hypochondria, as per the FAQ [V1.0, section
//! 2.1]."* and *"Triggers even if you assign damage to an asset you control
//! (you're still taking damage, even if you reassign it)."*
//!
//! The "assets count" half is restated on another card's page
//! (<https://arkhamdb.com/card/02261>): *"This does mean that, if you activated
//! the ability on [Beat Cop](https://arkhamdb.com/card/01028) while you had
//! [Hypochondria](https://arkhamdb.com/card/01100) in your threat area, “you”
//! would have been dealt damage, and you must then take 1 direct horror."*
//!
//! **Cell: the `after` cell of the `DamageDealt` condition**, which is what
//! "After you take" names: the Forced is [`EventPattern::HarmTaken`]
//! `{ Damage, You }`, and its horror is direct.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, EventPattern, EventTiming, HarmKind, HarmTakenScope, IntExpr, InvestigatorTarget,
};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Hypochondria.
pub const CODE: CardCode = CardCode::from_static("01100");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// The Revelation, the Forced, then the `[action] [action]` discard.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::revelation(dsl::put_into_threat_area(CODE)),
        dsl::forced_on_event(
            EventPattern::HarmTaken {
                kind: HarmKind::Damage,
                scope: HarmTakenScope::You,
            },
            EventTiming::After,
            dsl::deal_direct_horror(InvestigatorTarget::You, IntExpr::Lit(1)),
        ),
        dsl::activated(2, vec![], dsl::discard_self()),
    ]
}
