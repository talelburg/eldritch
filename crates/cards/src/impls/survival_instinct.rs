//! Survival Instinct (Survivor skill, 01081).
//!
//! ```text
//! Innate.
//! 1 agility icon.
//! If this skill test is successful during an evasion attempt, the evading
//! investigator may immediately disengage from each other enemy engaged with
//! him or her, and may move to a connecting location.
//! ```
//!
//! The agility icon is printed metadata. `abilities()` is the one
//! [`Trigger::OnSkillTestResolution`] ability on a success, gated by an
//! [`if_`](dsl::if_) over [`Condition::SkillTestKind`] of
//! [`SkillTestKind::Evade`] — Deduction 01039's kind gate. It is a result
//! addition: the disengage and move are consequences of its own, not a change
//! to the evasion's. On any other test, or a failed evasion, the card is inert.
//!
//! The addition is the performer's (`dsl::adds_result_for_performer`), not
//! its committer's, so *"the evading investigator"* is who acts and is asked
//! each "may" even when someone else committed the card. The evasion's own
//! follow-up resolves before the card's ability, so by then the evaded enemy
//! is already disengaged and exhausted, and [`EnemyScope::engaged_with_you`] is
//! exactly *"each other enemy"*.
//!
//! Three steps, in order:
//!
//! 1. **Disengage** — one Decision between disengaging from each other enemy
//!    and not. Ruling (<https://arkhamdb.com/card/01081>): *"The clause "may
//!    immediately disengage from each other enemy" gives you the choice whether
//!    or not to disengage from "each other enemy", but doesn't allow you to
//!    pick and choose which to disengage from."* So the choice is all-or-none,
//!    a [`for_each`](dsl::for_each) over [`EnemyScope::engaged_with_you`] or
//!    nothing.
//! 2. **Move** — a second Decision between moving to a connecting location
//!    ([`move_to_location`](dsl::move_to_location)) and not. It is asked only
//!    when there is one the evader can enter: otherwise the decline would be
//!    the one live branch, and interactive play shows a lone branch as a
//!    prompt. Enemies still engaged move along.
//! 3. **Engage** — enemies disengaged in step 1 are still ready. The
//!    engagement rule (`glossary/Enemy_Engagement.md`: *"Any time a ready
//!    unengaged enemy is at the same location as an investigator, it engages
//!    that investigator, …"*) applies to them once the card has resolved:
//!    without a move they engage the evader again. Elusive's step, applied by
//!    hand. TODO(#1087): drop it once engagement is a settle check.
//!
//! **Each "may" declines through a native that does nothing.** A
//! [`choose_one`](dsl::choose_one) offers only the branches the change-state
//! check cannot prove inert, and an empty [`seq`](dsl::seq) is provably inert,
//! so a "don't" branch written as one would be dropped and the other branch
//! taken unasked. An opaque native is never proved inert, so the decline is
//! always offered. The other branch's liveness still filters the choice: with
//! no other enemy engaged the disengage branch is inert, the decline is the
//! one live branch, and nothing is asked.
//!
//! [`Trigger::OnSkillTestResolution`]: card_dsl::dsl::Trigger::OnSkillTestResolution

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, Condition, EnemyScope, EnemyTarget, LocationScope, SkillTestKind, TestOutcome,
};
use game_core::card_registry::{CardRecord, CardRegistry};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{self, EngineOutcome, NativeCx};
use game_core::state::GameState;

/// `ArkhamDB` code for the original-Core printing.
pub const CODE: CardCode = CardCode::from_static("01081");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .effects(&[(DECLINE, decline), (ENGAGE, engage_ready_enemies)])
    .conditions(&[(CAN_MOVE, can_move)]);

/// Native tag: the "don't" branch of each "may".
const DECLINE: &str = "01081:decline";
/// Native tag: the engagement rule, once the card has resolved.
const ENGAGE: &str = "01081:engage";
/// Native-condition tag: there is a connecting location the evader can enter.
const CAN_MOVE: &str = "01081:can-move";

/// Label for disengaging, the first "may".
const DISENGAGE_LABEL: &str = "Disengage from each other enemy engaged with you";
/// Label for declining it.
const STAY_ENGAGED_LABEL: &str = "Do not disengage";
/// Label for moving, the second "may".
const MOVE_LABEL: &str = "Move to a connecting location";
/// Label for declining it.
const STAY_LABEL: &str = "Do not move";

/// On a successful evasion: may disengage from each other enemy, may move to a
/// connecting location, then the engagement rule.
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![dsl::adds_result_for_performer(
        TestOutcome::Success,
        dsl::if_(
            Condition::SkillTestKind(SkillTestKind::Evade),
            dsl::seq([
                dsl::choose_one([
                    (
                        DISENGAGE_LABEL,
                        dsl::for_each(
                            EnemyScope::engaged_with_you(),
                            dsl::disengage(EnemyTarget::Each),
                        ),
                    ),
                    (STAY_ENGAGED_LABEL, dsl::native(DECLINE)),
                ]),
                dsl::if_(
                    dsl::native_condition(CAN_MOVE),
                    dsl::choose_one([
                        (MOVE_LABEL, dsl::move_to_location(destination())),
                        (STAY_LABEL, dsl::native(DECLINE)),
                    ]),
                ),
                dsl::native(ENGAGE),
            ]),
        ),
    )]
}

/// *"a connecting location"*.
fn destination() -> LocationScope {
    LocationScope::anywhere().connecting()
}

/// Whether the move is worth asking about: there is somewhere to go.
fn can_move(state: &GameState, cards: &CardRegistry, ctx: &EvalContext) -> bool {
    !engine::legal_destinations(state, cards, ctx.controller, &destination()).is_empty()
}

/// A "may" declined: nothing happens.
fn decline(_cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    EngineOutcome::Done
}

/// Step 3: the engagement rule, applied by hand once the card has resolved.
fn engage_ready_enemies(cx: &mut NativeCx, _ctx: &EvalContext) -> EngineOutcome {
    cx.engage_ready_enemies();
    EngineOutcome::Done
}
