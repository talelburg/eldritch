//! Combat helpers: the fight scope and enemy damage. Investigator harm lives in
//! `harm`, and the enemy attack loop in `attack`.

use card_dsl::dsl::{EnemyScope, LocationSet};

use crate::card_registry::{self, CardRegistry};
use crate::engine::board;
use crate::engine::dispatch::emit;
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{EnemyId, GameState, InvestigatorId};

mod attack;
mod harm;

pub(crate) use attack::restrict_until_end_of_round;
pub(super) use attack::{
    deal_enemy_attack, drive_aoo, drive_parked_attack_loop, drive_retaliate, enemy_may_attack,
    order_pick_request, resolve_attacks_for_investigator, resume_attack_order_pick,
};
pub(super) use harm::{
    asset_overflowed, defeat_asset, distribution_request, place_deal, resume_damage_distribution,
    sanity_reached,
};
pub(crate) use harm::{deal_harm, deal_harm_to_each, drive_deal_damage};

/// The scope of enemies a Fight (basic action or designated **Fight** ability)
/// may target: any enemy *at your location*. Per RR you choose an enemy at your
/// location to attack and need not already be engaged, so this is co-located
/// (`EnemyScope::at(Here)`), not engaged-only. Its only reader is the Fight action's
/// [`candidates`](crate::engine::dispatch::actions::fight::candidates), which
/// is what the basic action's target validation, the turn menu, the activation
/// pre-cost gate (`designator::can_perform`) and the evaluator's target
/// grounding (`ground_designated_enemy`) all read in turn.
pub(crate) fn fight_target_scope() -> EnemyScope {
    EnemyScope::at(LocationSet::Here)
}

/// Enemies matching an [`EnemyScope`](card_dsl::dsl::EnemyScope), in `BTreeMap`
/// (id) order so the `OptionId` index replays deterministically. Honours the
/// location set, the `exhausted` filter (Sneak Attack 01052's *"an exhausted
/// enemy at your location"*) and the `exempt` filter (Stray Cat 01076's *"a
/// non-\[\[Elite\]\] enemy"*), which is matched against the enemy's card
/// metadata. Shared by the evaluator's choice-grounding and the activation
/// pre-cost target check, so a narrowed scope narrows the activation and the
/// prompt alike.
pub(crate) fn enemies_in_scope(
    state: &GameState,
    cards: &CardRegistry,
    controller: InvestigatorId,
    scope: &EnemyScope,
) -> Vec<EnemyId> {
    let mut enemies = enemies_in_scope_before_exemption(state, controller, scope);
    if let Some(exempt) = &scope.exempt {
        enemies.retain(|id| {
            !state
                .enemies
                .get(id)
                .is_some_and(|e| card_registry::card_matches(cards, &e.code, exempt))
        });
    }
    enemies
}

/// [`enemies_in_scope`] without its `exempt` filter, for the readers that hold
/// no card registry: a **superset** of the scope's enemies. The evaluator's
/// change-state check reads it, which its conservative contract allows (it may
/// admit an ability that then has no target, never refuse one that has), and
/// the Fight scope, which exempts nothing.
pub(crate) fn enemies_in_scope_before_exemption(
    state: &GameState,
    controller: InvestigatorId,
    scope: &EnemyScope,
) -> Vec<EnemyId> {
    let EnemyScope {
        at,
        exhausted,
        exempt: _,
    } = *scope;
    let here = match at {
        LocationSet::Anywhere => None,
        LocationSet::Here => match state
            .investigators
            .get(&controller)
            .and_then(|i| i.current_location)
        {
            Some(here) => Some(here),
            None => return Vec::new(),
        },
    };
    state
        .enemies
        .iter()
        .filter(|(_, e)| here.is_none_or(|here| e.current_location == Some(here)))
        .filter(|(_, e)| exhausted.is_none_or(|want| e.exhausted == want))
        .map(|(id, _)| *id)
        .collect()
}

/// The entry point for card effects to deal damage to an enemy.
///
/// A thin wrapper over `damage_enemy` that a card-local native reaches as
/// [`NativeCx::deal_damage_to_enemy`](crate::engine::NativeCx::deal_damage_to_enemy),
/// so the `cards` crate can resolve `Effect::Native` retaliate effects — first
/// consumer: Guard Dog 01021's "Deal 1 damage to the attacking enemy."
/// Reusing `damage_enemy` means a card that defeats its target here runs
/// the same defeat cascade (`EnemyDefeated`, victory display) as the Fight
/// action — intended.
pub(crate) fn deal_damage_to_enemy(
    cx: &mut Cx,
    enemy_id: EnemyId,
    amount: u8,
    by: Option<InvestigatorId>,
) {
    damage_enemy(cx, enemy_id, amount, by);
}

/// Apply `amount` damage to an enemy, then [defeat it](defeat_enemy) if that
/// reaches its health. `by` attributes the defeat for
/// trigger-window consumers (e.g. Roland's reaction). Used by Fight
/// today and by card effects via [`deal_damage_to_enemy`]. A deal that hits
/// others too takes the two halves apart, so everything is placed before
/// anything is defeated (`harm::place_deal`).
pub(super) fn damage_enemy(cx: &mut Cx, enemy_id: EnemyId, amount: u8, by: Option<InvestigatorId>) {
    if place_damage_on_enemy(cx, enemy_id, amount) {
        defeat_enemy(cx, enemy_id, by);
    }
}

/// Place `amount` damage on an enemy and emit [`Event::EnemyDamaged`]. Returns
/// whether its damage has reached its health, so that it is to be defeated,
/// which is the caller's to do.
fn place_damage_on_enemy(cx: &mut Cx, enemy_id: EnemyId, amount: u8) -> bool {
    let enemy = cx.state.enemies.get_mut(&enemy_id).unwrap_or_else(|| {
        unreachable!(
            "place_damage_on_enemy: enemy {enemy_id:?} is not in state.enemies; \
             this is a state-corruption invariant violation"
        )
    });
    let new_damage = enemy.damage.saturating_add(amount).min(enemy.max_health);
    enemy.damage = new_damage;
    cx.events.push(Event::EnemyDamaged {
        enemy: enemy_id,
        amount,
        new_damage,
    });
    new_damage >= enemy.max_health
}

/// Defeat an enemy: emit `EnemyDefeated` and remove it from `state.enemies`.
/// `by` is the investigator who defeated it, if any.
fn defeat_enemy(cx: &mut Cx, enemy_id: EnemyId, by: Option<InvestigatorId>) {
    let enemy = cx.state.enemies.get(&enemy_id).unwrap_or_else(|| {
        unreachable!(
            "defeat_enemy: enemy {enemy_id:?} is not in state.enemies; \
             this is a state-corruption invariant violation"
        )
    });
    let defeated_code = enemy.code.clone(); // capture before the enemy is removed
    let defeated_victory = enemy.victory; // ditto
    cx.events.push(Event::EnemyDefeated {
        enemy: enemy_id,
        by,
    });
    // The defeated enemy leaves play after `EnemyDefeated`, so its disposal
    // event follows it. `glossary/Defeat.md`: *"that enemy is defeated and
    // placed on the encounter discard pile (or on its owner's discard pile
    // if it is a weakness)"* — which is the exit's owner rule: an encounter
    // enemy is the encounter deck's, and a weakness enemy such as Silver
    // Twilight Acolyte 01102 is its bearer's (`glossary/Weakness.md`). Its
    // attachments are discarded with it, each by its own owner
    // (`glossary/Leaves_Play.md`).
    //
    // A Victory enemy goes to the victory display *instead*:
    // `glossary/Victory_Display_Victory_Points.md`, *"As a victory point
    // enemy is defeated, place the card in the victory display instead of
    // in the discard pile."*
    //
    // The router refuses only a card instance that cannot leave play, never
    // an enemy, so the exit's answer carries nothing to act on here.
    let _left = if let Some(victory) = defeated_victory.filter(|v| *v > 0) {
        board::place_in_victory_display(cx, enemy_id, victory)
    } else {
        board::discard_from_play(cx, enemy_id)
    };
    // Enemy defeated: dispatch the timing point through the unified
    // chokepoint. `queue_event` queues the after-defeat
    // reaction window (Roland 01001) and the forced act objectives (act 3's
    // advance-on-Ghoul-Priest-defeat) as frames for the `drive` loop.
    //
    // This is a **tail-position emit** even though it doesn't look like one
    // (ADR 0003). In a fight the caller is a skill-test follow-up step, and
    // `apply_follow_up_step` pre-advances the `SkillTest` cursor *before* the
    // follow-up pushes anything, while `advance` yields whenever the
    // `SkillTest` is no longer the top frame. So the queued frames resolve
    // first and the test resumes at the already-advanced cursor afterwards —
    // no post-emit work runs here. This helper's other callers
    // (`deal_damage_to_enemy` and `place_deal`) have their own
    // frames, and the loop drives what was queued. A deal's placement goes
    // on to the rest of its defeats first, which are part of what the
    // queued cells come after.
    emit::queue_event(
        cx,
        &TimingEvent::EnemyDefeated {
            enemy: enemy_id,
            by,
            code: defeated_code,
        },
    );
}

#[cfg(test)]
mod tests;
