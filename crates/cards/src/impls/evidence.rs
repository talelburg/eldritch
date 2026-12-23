//! Evidence! (Neutral event, 01022).
//!
//! Card text (verbatim, `data/arkhamdb-snapshot/pack/core/core.json`):
//!
//! ```text
//! Fast. Play after you defeat an enemy.
//! Discover 1 clue at your location.
//! ```
//!
//! # Scope
//!
//! Evidence! is Roland Banks 01001's `[reaction]` ("After you defeat an
//! enemy: Discover 1 clue at your location.") sourced from hand instead of
//! from play — the identical [`Trigger::OnEvent`] declaration, minus Roland's
//! once-per-round [`UsageLimit`]. Per `glossary/Fast.md`, a fast event whose
//! instructions specify an after timing point *"may be played as if the
//! described timing point were a triggering condition for playing the card"*,
//! so the play-timing predicate IS the `OnEvent` pattern. The Fast/cost/Insight
//! metadata comes from the generated corpus.
//!
//! **Cell: the `after` cell of the `EnemyDefeated` condition.** The printed
//! word is *"after"* — *"Fast. Play after you defeat an enemy."* — and
//! `glossary/After.md` puts that *"immediately after the specified timing point
//! or triggering condition has fully resolved."* So the defeat is complete —
//! the enemy out of play, any victory points banked — before the clue is
//! discovered, which is also what puts this behind act 01110's `at`-cell *"If
//! the Ghoul Priest is Defeated"* objective on the same defeat. The ruling
//! constrains the effect rather than the cell: *"You can only 'discover' a clue
//! if there is a clue on your location."* (<https://arkhamdb.com/card/01022>).
//!
//! [`Trigger::OnEvent`]: card_dsl::dsl::Trigger::OnEvent
//! [`UsageLimit`]: card_dsl::dsl::UsageLimit

use card_dsl::dsl::{self, Ability, EventPattern, EventTiming, LocationTarget};
use card_dsl::card_data::CardCode;
use game_core::card_registry::CardRecord;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01022");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities);

/// Evidence!'s "Play after you defeat an enemy. / Discover 1 clue at your
/// location." — Roland 01001's reaction without the usage limit.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::reaction_on_event(
        EventPattern::EnemyDefeated {
            by_controller: true,
            code: None,
        },
        EventTiming::After,
        dsl::discover_clue(LocationTarget::YourLocation, 1),
    )]
}
