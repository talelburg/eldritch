//! Dissonant Voices (The Gathering treachery, 01165).
//!
//! ```text
//! Revelation - Put Dissonant Voices into play in your threat area.
//! You cannot play assets or events.
//! Forced - At the end of the round: Discard Dissonant Voices.
//! ```
//!
//! Persistent treachery: it has non-Revelation abilities (two constant
//! `CannotPlay`s and a forced self-discard), so
//! `resolve_encounter_card` does not auto-discard it. The Revelation uses
//! the shared `Effect::PutIntoThreatArea`; the `CannotPlay`s
//! are read by `play_card` via `play_is_prohibited`; the forced
//! `Effect::DiscardSelf` fires on `RoundEnded` (resolving alongside the
//! agenda's round-end forced effect via the dispatcher's deterministic
//! multi-resolve).
//!
//! **Cell: the `at` cell of the `RoundEnded` condition.** The printed word is
//! *"At"* — *"**Forced** - At the end of the round: Discard Dissonant
//! Voices."* — and `glossary/At.md` puts such abilities *"in between any
//! "when..." abilities and any "after..." abilities with the same triggering
//! condition."* So act 01109 The Barrier's *"When the round ends"* objective
//! gets its clue-spend in first, and this self-discard follows it. The card has
//! no rulings (recorded in `data/arkhamdb-faq/no-rulings.txt`).

use card_dsl::card_data::{CardCode, CardType};
use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, InvestigatorConstant};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for Dissonant Voices.
pub const CODE: CardCode = CardCode::from_static("01165");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::revelation(dsl::put_into_threat_area(CODE)),
        dsl::constant(dsl::controller(InvestigatorConstant::CannotPlay(
            CardType::Asset
        ))),
        dsl::constant(dsl::controller(InvestigatorConstant::CannotPlay(
            CardType::Event
        ))),
        dsl::forced_on_event(
            EventPattern::RoundEnded,
            EventTiming::At,
            dsl::discard_self(),
        ),
    ]
}
