//! Combat helpers: the fight scope and enemy damage. Investigator harm lives in
//! `harm`, and the enemy attack loop in `attack`.

use card_dsl::dsl::{EnemyScope, LocationSet};

use crate::card_registry::{self, CardRegistry};
use crate::engine::board;
use crate::engine::dispatch::defeat;
use crate::engine::{pathfinding, Cx};
use crate::event::Event;
use crate::state::{DefeatedEnemy, Defeats, EnemyId, GameState, InvestigatorId};

mod attack;
mod harm;

pub(crate) use attack::prevent_attacks_until_end_of_round;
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
/// (id) order so the `OptionId` index replays deterministically. The scope's
/// `only` and `exempt` filters (The Gathering 01104's *"\[\[Ghoul\]\]
/// enemies"*, Stray Cat 01076's *"a non-\[\[Elite\]\] enemy"*) are matched
/// against the enemy's card metadata.
///
/// The one reading of a scope: choice-grounding, the activation pre-cost target
/// check, a fan-out, a count and the change-state check all ask it, so a
/// narrowed scope narrows them alike.
pub(crate) fn enemies_in_scope(
    state: &GameState,
    cards: &CardRegistry,
    controller: InvestigatorId,
    scope: &EnemyScope,
) -> Vec<EnemyId> {
    let mut enemies = enemies_in_scope_before_card_filters(state, controller, scope);
    enemies.retain(|id| {
        let passes = |filter| card_registry::card_matches(cards, &state.enemies[id].code, filter);
        scope.only.as_deref().is_none_or(passes) && !scope.exempt.as_deref().is_some_and(passes)
    });
    enemies
}

/// The enemies in `scope` nearest to `controller`, tied, in enemy-id order.
/// Empty only when the scope is.
///
/// Distance is measured on the full connection graph
/// ([`pathfinding::bfs_distance`]). If no enemy in the scope has a path, or the
/// controller is at no location, all of them tie: *"Even if it has no valid
/// path to an investigator, an enemy can still qualify as the "nearest" enemy
/// if there are no other enemies in play that are nearer."*
/// (<https://arkhamdb.com/card/01171>)
pub(crate) fn nearest_enemies_in_scope(
    state: &GameState,
    cards: &CardRegistry,
    controller: InvestigatorId,
    scope: &EnemyScope,
) -> Vec<EnemyId> {
    let from = state
        .investigators
        .get(&controller)
        .and_then(|inv| inv.current_location);
    let distance =
        |id: &EnemyId| pathfinding::bfs_distance(state, from?, state.enemies[id].current_location?);
    let in_scope: Vec<(EnemyId, Option<u32>)> = enemies_in_scope(state, cards, controller, scope)
        .into_iter()
        .map(|id| (id, distance(&id)))
        .collect();
    let nearest = in_scope.iter().filter_map(|(_, distance)| *distance).min();
    in_scope
        .into_iter()
        .filter(|(_, distance)| *distance == nearest)
        .map(|(id, _)| id)
        .collect()
}

/// [`enemies_in_scope`] without the `only` and `exempt` filters, which need a
/// card registry. For the Fight action's target list, whose
/// [`fight_target_scope`] names neither.
pub(crate) fn enemies_in_scope_before_card_filters(
    state: &GameState,
    controller: InvestigatorId,
    scope: &EnemyScope,
) -> Vec<EnemyId> {
    let EnemyScope {
        at,
        exhausted,
        engaged_with_you,
        only: _,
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
        .filter(|(id, _)| !engaged_with_you || state.is_engaged_with(**id, controller))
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

/// Apply `amount` damage to an enemy, then
/// [defeat it](defeat::defeat_together) if that reaches its health. `by`
/// attributes the defeat for trigger-window consumers (e.g. Roland's reaction). Used by Fight
/// today and by card effects via [`deal_damage_to_enemy`]. A deal that hits
/// others too takes the two halves apart, so everything is placed before
/// anything is defeated (`harm::place_deal`).
pub(super) fn damage_enemy(cx: &mut Cx, enemy_id: EnemyId, amount: u8, by: Option<InvestigatorId>) {
    if let Some(at_its_limit) = place_damage_on_enemy(cx, enemy_id, amount) {
        // A **tail-position emit** even though it doesn't look like one
        // (ADR 0003). In a fight the caller is a skill-test follow-up step, and
        // `apply_follow_up_step` pre-advances the `SkillTest` cursor *before*
        // the follow-up pushes anything, while `advance` yields whenever the
        // `SkillTest` is no longer the top frame. So the queued frames resolve
        // first and the test resumes at the already-advanced cursor afterwards.
        defeat::defeat_together(
            cx,
            Defeats {
                enemies: vec![at_its_limit],
                by,
                ..Defeats::default()
            },
        );
    }
}

/// Place `amount` damage on an enemy and emit [`Event::EnemyDamaged`]. Returns
/// the enemy if its damage has reached its health, so that it is to be defeated,
/// which is the caller's to do.
fn place_damage_on_enemy(cx: &mut Cx, enemy_id: EnemyId, amount: u8) -> Option<DefeatedEnemy> {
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
    (new_damage >= enemy.max_health).then(|| DefeatedEnemy {
        enemy: enemy_id,
        code: enemy.code.clone(),
    })
}

/// Take a defeated enemy out of play, logging its [`Event::EnemyDefeated`].
/// `by` is the investigator who defeated it, if any. Called only as a defeat
/// resolves ([`defeat::defeat_together`]).
pub(super) fn remove_defeated_enemy(cx: &mut Cx, enemy_id: EnemyId, by: Option<InvestigatorId>) {
    // Captured before the enemy is removed.
    let enemy = cx.state.enemies.get(&enemy_id).unwrap_or_else(|| {
        unreachable!(
            "remove_defeated_enemy: enemy {enemy_id:?} is not in state.enemies; \
             this is a state-corruption invariant violation"
        )
    });
    let defeated_victory = enemy.victory;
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
}

#[cfg(test)]
mod tests;
