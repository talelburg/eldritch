//! On Wings of Darkness (Nightgaunts treachery, 01173).
//!
//! ```text
//! Revelation - Test [agility] (4). If you fail, take 1 horror and 1 damage.
//!   Then, disengage with each non-[[Nightgaunt]] enemy engaged with you and move
//!   to a [[Central]] location.
//! ```
//!
//! **Everything after the test is in its failure branch**, the *"Then"* sentence
//! included. Rulings (<https://arkhamdb.com/card/01173>): *"If you pass the test,
//! nothing happens."* and *"If you fail the test, you take 1 damage and 1 horror,
//! then move to Rivertown."*
//!
//! On a failure, in order:
//!
//! 1. **The damage and horror**, as one deal
//!    ([`Effect::DealDamageAndHorror`](dsl::Effect::DealDamageAndHorror)).
//! 2. **Disengage** from each enemy engaged with you that is no Nightgaunt. A
//!    Nightgaunt stays engaged, so the move brings it along.
//! 3. **Move** to a Central location, connecting or not and revealed or not. In
//!    The Midnight Masks that is Rivertown. With no other Central location you
//!    stay where you are.
//! 4. **Engage** — the disengaged enemies are still ready, so the engagement rule
//!    applies to them once the card has resolved
//!    (`glossary/Enemy_Engagement.md`: *"Any time a ready unengaged enemy is at
//!    the same location as an investigator, it engages that investigator, …"*):
//!    with no move they engage you again. Elusive 01050's step, applied by hand.
//!    TODO(#1087): drop it once engagement is a settle check.

use card_dsl::card_data::{CardCode, SkillKind};
use card_dsl::dsl::{
    self, Ability, CardFilter, EnemyScope, EnemyTarget, InvestigatorTarget, LocationScope,
};
use game_core::card_registry::CardRecord;
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};

use crate::generated::traits::{CENTRAL, NIGHTGAUNT};

/// `ArkhamDB` code for On Wings of Darkness.
pub const CODE: CardCode = CardCode::from_static("01173");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord =
    CardRecord::new(CODE, abilities).effects(&[(ENGAGE, engage_ready_enemies)]);

/// Native tag: the engagement rule, once the card has resolved.
const ENGAGE: &str = "01173:engage";

/// The Revelation's agility (4) test, whose failure harms you, breaks you off
/// from every enemy but Nightgaunts and moves you to a Central location.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::revelation(dsl::skill_test(
        SkillKind::Agility,
        4,
        None,
        Some(dsl::seq([
            dsl::deal_damage_and_horror(InvestigatorTarget::You, 1, 1),
            dsl::for_each(
                EnemyScope::engaged_with_you().except(CardFilter::with_trait(NIGHTGAUNT)),
                dsl::disengage(EnemyTarget::Each),
            ),
            dsl::move_to_location(LocationScope::anywhere().only(CardFilter::with_trait(CENTRAL)),),
            dsl::native(ENGAGE),
        ])),
    ))]
}

/// Step 4: the engagement rule, applied by hand once the card has resolved.
fn engage_ready_enemies(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.engage_ready_enemies();
    EngineOutcome::Done
}
