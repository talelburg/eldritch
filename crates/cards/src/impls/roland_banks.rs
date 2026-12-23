//! Roland Banks (Guardian investigator, 01001).
//!
//! ```text
//! Roland Banks. The Fed.
//! Agency. Detective.
//! Willpower 3. Intellect 3. Combat 4. Agility 2.
//! Health 9. Sanity 5.
//!
//! [reaction] After you defeat an enemy: Discover 1 clue at your
//! location. (Limit once per round.)
//! [elder_sign] effect: +1 for each clue on your location.
//! ```
//!
//! # Scope
//!
//! `abilities()` ships both halves: the `[reaction]` and the
//! `[elder_sign]`. The elder sign is a [`ChaosSymbolAbility::ElderSign`] with a
//! modifier-only token outcome, `IntExpr::Count(Quantity::CluesAtControllerLocation)`
//! — "+1 for each clue on your location" — which the skill-test resolution
//! records unevaluated when Roland's elder-sign token is drawn and reads at
//! ST.5. Reached via `investigator_card.code`.
//!
//! The reaction compiles to a [`Trigger::OnEvent`] with the
//! [`EventPattern::EnemyDefeated`] pattern narrowed by
//! `by_controller: true` (Roland's "After **you** defeat an enemy")
//! at [`EventTiming::After`], discovering 1 clue at
//! [`LocationTarget::YourLocation`]. The "Limit once per round"
//! clause attaches as a [`UsageLimit`] with `count: 1, period:
//! UsagePeriod::Round`.
//!
//! **Cell: the `after` cell of the `EnemyDefeated` condition**, for the
//! `[reaction]`. The printed word is *"After"* — *"\[reaction\] After you
//! defeat an enemy: Discover 1 clue at your location. (Limit once per round.)"*
//! — and `glossary/After.md` puts that *"immediately after the specified timing
//! point or triggering condition has fully resolved."* So the defeat is
//! complete before the clue is discovered, and act 01110's `at`-cell objective
//! on the same defeat beats this reaction to it. The rulings widen *whose*
//! defeat counts rather than moving the cell: *"You can trigger Roland's
//! \[reaction\] reaction after you use any card under your control to defeat an
//! enemy (e.g. Guard Dog)."* (<https://arkhamdb.com/card/01001>).
//!
//! [`Trigger::OnEvent`]: card_dsl::dsl::Trigger::OnEvent
//! [`ChaosSymbolAbility::ElderSign`]: card_dsl::dsl::ChaosSymbolAbility::ElderSign
//! [`EventPattern::EnemyDefeated`]: card_dsl::dsl::EventPattern::EnemyDefeated
//! [`EventTiming::After`]: card_dsl::dsl::EventTiming::After
//! [`LocationTarget::YourLocation`]: card_dsl::dsl::LocationTarget::YourLocation
//! [`UsageLimit`]: card_dsl::dsl::UsageLimit

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, EventPattern, EventTiming, IntExpr, LimitScope, LocationTarget, Quantity,
    UsageLimit, UsagePeriod,
};
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01001");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Roland's two printed abilities:
///
/// - `[reaction]` "After you defeat an enemy: Discover 1 clue at your
///   location. (Limit once per round.)"
/// - `[elder_sign]` effect: "+1 for each clue on your location."
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::reaction_on_event(
            EventPattern::EnemyDefeated {
                by_controller: true,
                code: None,
            },
            EventTiming::After,
            dsl::discover_clue(LocationTarget::YourLocation, 1),
        )
        .with_usage_limit(UsageLimit {
            count: 1,
            period: UsagePeriod::Round,
            scope: LimitScope::Player,
        }),
        // [elder_sign] effect: +1 for each clue on your location. (01001.)
        dsl::elder_sign(IntExpr::Count(Quantity::CluesAtControllerLocation)),
    ]
}
