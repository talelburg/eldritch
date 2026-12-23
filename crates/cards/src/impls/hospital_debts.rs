//! Hospital Debts ("Skids" O'Toole signature weakness, 01011).
//!
//! ```text
//! Revelation - Put Hospital Debts into play in your threat area.
//! [fast]: Move 1 resource from your resource pool to Hospital Debts. (Limit
//!   twice per round.)
//! Forced - When the game ends, if Hospital Debts has fewer than 6 resources
//!   on it: You earn 2 fewer experience for this scenario.
//! ```
//!
//! Persistent treachery: the Revelation self-places into the threat area
//! (`Effect::PutIntoThreatArea`), so `resolve_encounter_card` does not discard
//! it. The `[fast]` ability is a zero-cost activation whose native moves the
//! resource through [`NativeCx::move_resources_to_card`]: a **move**, so it
//! announces neither a gain nor a payment, and the count sits on
//! `CardInPlay::resources`.
//!
//! **Anyone standing with "Skids" may trigger it.** Ruling
//! (<https://arkhamdb.com/card/01011>): *"Any investigator at the same location
//! as "Skids" O'Toole with Hospital Debts in his threat area may trigger the
//! \[lighting\] to add resources to Hospital Debts, as per the FAQ \[V1.0, section
//! 2.1\]."* The reachability predicate already reaches a co-located threat-area
//! treachery, and "your resource pool" is the triggering investigator's: the
//! ability's controller is its activator.
//!
//! **The limit is each investigator's own.** `glossary/Limits_and_Maximums.md`:
//! *"Unless stated otherwise, limits are player specific."* — so Skids and a
//! friend beside him get two triggers a round each; the engine keys usage by
//! card instance and triggering investigator.
//!
//! **An empty pool offers nothing.** The native is opaque to the change-state
//! check, so `HAS_RESOURCE_TAG` gates the ability on the triggering
//! investigator holding at least 1 resource, Cover Up 01007's `HAS_CLUES_TAG`
//! pattern.
//!
//! **Cell: the `when` cell of the `GameEnd` condition** for the Forced. The
//! printed word is *"When the game ends"*, and the game's ending is a bare
//! milestone, so nothing happens between the cells. The same declaration is
//! scanned at elimination's step 0 (`glossary/Elimination.md`: *"Trigger any
//! “when the game ends” abilities on each weakness the eliminated investigator
//! owns that is in play. Then, remove those weaknesses from the game."*), which
//! the card's second ruling asks for
//! (<https://arkhamdb.com/card/01011>): *"If "Skids" is eliminated (by being
//! defeated or taking a **resign** action) while Hospital Debts is in play,
//! Hospital Debts' **Forced** effect triggers, as per the FAQ \[V1.0, section
//! 'Rulebook errata', topic "Elimination"\]."* The weakness then leaves the
//! game, so an elimination that ends the scenario triggers it once.
//!
//! **The Forced's *"if Hospital Debts has fewer than 6 resources on it"* is an
//! initiation condition.** `glossary/Ability.md`: *"If a forced ability does not
//! have the potential to change the game state, the ability does not
//! initiate."* So `UNPAID_TAG` gates it, and with 6 or more neither scan
//! collects it and nothing is asked. It initiates even where the engine's floor
//! of 0 would absorb the penalty, which nobody can know before the count.

use card_dsl::card_data::CardCode;
use card_dsl::dsl::{
    self, Ability, EventPattern, EventTiming, LimitScope, UsageLimit, UsagePeriod,
};
use game_core::card_registry::{CardRecord, CardRegistry};
use game_core::engine::board::{self, MoveResourcesError};
use game_core::engine::evaluator::EvalContext;
use game_core::engine::{EngineOutcome, NativeCx};
use game_core::state::{CardInstanceId, GameState, InvestigatorId};

/// `ArkhamDB` code for Hospital Debts.
pub const CODE: CardCode = CardCode::from_static("01011");

/// This card's registration, listed in [`ALL`](super::ALL).
pub const CARD: CardRecord = CardRecord::new(CODE, abilities)
    .effects(&[(MOVE_TAG, move_resource), (PENALTY_TAG, earn_fewer)])
    .conditions(&[(HAS_RESOURCE_TAG, has_resource), (UNPAID_TAG, is_unpaid)]);

/// Native tag: move 1 resource from the triggerer's pool onto Hospital Debts.
const MOVE_TAG: &str = "01011:move-resource";
/// Native-condition tag: the triggering investigator has a resource to move.
const HAS_RESOURCE_TAG: &str = "01011:has-resource";
/// Native tag: the bearer earns 2 fewer experience.
const PENALTY_TAG: &str = "01011:earn-fewer";
/// Native-condition tag: Hospital Debts has fewer than 6 resources on it.
const UNPAID_TAG: &str = "01011:unpaid";

/// The resources that pay the debt off.
const PAID_OFF: u8 = 6;

/// Hospital Debts' printed abilities:
///
/// - *"Revelation - Put Hospital Debts into play in your threat area."*
/// - `[fast]` *"Move 1 resource from your resource pool to Hospital Debts.
///   (Limit twice per round.)"*
/// - *"Forced - When the game ends, if Hospital Debts has fewer than 6 resources
///   on it: You earn 2 fewer experience for this scenario."*
#[must_use]
pub fn abilities() -> Vec<Ability> {
    dsl::abilities![
        dsl::revelation(dsl::put_into_threat_area(CODE)),
        dsl::activated(0, vec![], dsl::native(MOVE_TAG))
            .with_usage_limit(UsageLimit {
                count: 2,
                period: UsagePeriod::Round,
                scope: LimitScope::Player,
            })
            .with_eligibility(dsl::native_condition(HAS_RESOURCE_TAG)),
        dsl::forced_on_event(
            EventPattern::GameEnd,
            EventTiming::When,
            dsl::native(PENALTY_TAG),
        )
        .with_eligibility(dsl::native_condition(UNPAID_TAG)),
    ]
}

/// True while the triggering investigator has at least 1 resource to move.
fn has_resource(state: &GameState, _cards: &CardRegistry, ctx: &EvalContext) -> bool {
    state
        .investigators
        .get(&ctx.controller)
        .is_some_and(|inv| inv.resources > 0)
}

/// *"Move 1 resource from your resource pool to Hospital Debts."* "Your" is
/// the triggering investigator. A Hospital Debts no longer in play has nowhere
/// to put it.
fn move_resource(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let Some(source) = ctx.source_instance() else {
        return EngineOutcome::Rejected {
            reason: "hospital_debts: no source instance".into(),
        };
    };
    match cx.move_resources_to_card(ctx.controller, source, 1) {
        Ok(()) | Err(MoveResourcesError::NotInPlay) => EngineOutcome::Done,
        Err(err) => EngineOutcome::Rejected {
            reason: format!("hospital_debts: moving a resource failed: {err:?}").into(),
        },
    }
}

/// Who bears the Hospital Debts `source`, while it has fewer than 6 resources on
/// it. "You" is the investigator whose threat area holds it
/// (`glossary/You_Your.md`: *"the investigator who has the card in his/her
/// threat area"*), read from where the card is.
fn unpaid_bearer(state: &GameState, source: CardInstanceId) -> Option<InvestigatorId> {
    let (card, placement) = board::find_instance(state, source)?;
    if card.resources >= PAID_OFF {
        return None;
    }
    placement.investigator()
}

/// *"if Hospital Debts has fewer than 6 resources on it"*.
fn is_unpaid(state: &GameState, _cards: &CardRegistry, ctx: &EvalContext) -> bool {
    ctx.source_instance()
        .and_then(|source| unpaid_bearer(state, source))
        .is_some()
}

/// *"You earn 2 fewer experience for this scenario."* The count is checked
/// again, as Cover Up 01007's trauma does: eligibility is read when the Forced
/// is collected, and one resolved before it could change the count.
fn earn_fewer(cx: &mut NativeCx, ctx: &EvalContext) -> EngineOutcome {
    let Some(source) = ctx.source_instance() else {
        return EngineOutcome::Rejected {
            reason: "hospital_debts penalty: no source instance".into(),
        };
    };
    if let Some(bearer) = unpaid_bearer(cx.state(), source) {
        cx.adjust_experience(bearer, -2);
    }
    EngineOutcome::Done
}
