//! Where an enemy or an investigator may move.
//!
//! [`legal_destinations`] lists where a card effect may move an investigator.
//! It rests on the movement blocks, which the rest of this header is about.
//!
//! A block is read by two predicates, deliberately not one. Barricade 01038 blocks **enemies**
//! and not investigators (*"Non-\[\[Elite\]\] enemies cannot move into attached
//! location."*); the Parlor 01115's unrevealed back blocks **investigators**
//! and not enemies (*"You cannot move into the Parlor."*). 01115's only
//! `ArkhamDB` ruling settles that the two sides really do diverge:
//!
//! > **Q:** Can enemies move into Parlor even when investigators are blocked
//! > by the barrier? **A:** Yes; in The Gathering scenario, enemies can move
//! > into The Parlor even when the investigators are blocked by the barrier.
//! > (March 2024)
//!
//! (<https://arkhamdb.com/card/01115>)
//!
//! # The shared posture
//!
//! **A block is checked against the compelled step, never baked into the
//! connection graph**. `data/rules-reference/rules/glossary/Nearest.md`:
//! *"Nearest refers to the entity of the specified kind at a location that can
//! be reached in the fewest number of connections, **even if one or more of
//! those connections are blocked by another card ability**."* So distances and
//! shortest paths run on the full graph and only the resulting step is
//! filtered — `glossary/Hunter.md` and `glossary/Patrol.md` both make the
//! blocked compelled step a **non-move** rather than a detour.
//!
//! The **exemption filter** is the one thing the two sides do not share: it is
//! the enemy side's alone, and there is no investigator analogue. It is the
//! declaring card's own — Barricade's printed *"Non-\[\[Elite\]\]"* — carried on
//! [`LocationConstant::EnemyMovementBlocked`], so this module names no trait.
//!
//! # Where a block can be printed
//!
//! Either on the location's own card or on something attached to it: a
//! [`LocationConstant`] affects *"the location it is on or attached to"*.
//! Barricade is an attachment; the Parlor's barrier is printed on the location
//! itself — on its **unrevealed back**, which the constant sweep in
//! [`abilities_in_effect`](crate::engine::abilities_in_effect) selects.
//!
//! A location has no "you", so a block whose condition needs one never applies,
//! one about the mover included.

use card_dsl::dsl::{LocationConstant, LocationScope};

use crate::card_registry::{self, CardRegistry};
use crate::engine::abilities_in_effect;
use crate::state::{Enemy, GameState, InvestigatorId, LocationId, Status};

/// Whether `enemy` may move into `loc`.
///
/// Blocked when a [`LocationConstant::EnemyMovementBlocked`] affects `loc` whose
/// exemption the enemy's printed card does not pass — a `None` exemption blocks
/// every enemy. Barricade 01038 supplies its own *"Non-\[\[Elite\]\]"* as that
/// exemption.
///
/// The exemption is checked by code through
/// [`card_registry::card_matches`], so a code `cards` doesn't know fails
/// closed and the enemy is blocked.
///
/// Shared by Hunter movement and forced enemy-movement effects (agenda
/// 01107's Ghoul move), so a barricade is honored consistently regardless of
/// what moves the enemy — and, per 01115's ruling above, an enemy is **not**
/// stopped by the Parlor's investigator-side barrier.
#[must_use]
pub fn enemy_can_enter_location(
    state: &GameState,
    cards: &CardRegistry,
    enemy: &Enemy,
    loc: LocationId,
) -> bool {
    let blocked =
        abilities_in_effect::any_reaching_location(state, cards, loc, |effect| match effect {
            LocationConstant::EnemyMovementBlocked { exempt } => {
                // Exempt only when the card names a filter and this enemy matches it.
                let is_exempt = exempt
                    .as_ref()
                    .is_some_and(|filter| card_registry::card_matches(cards, &enemy.code, filter));
                !is_exempt
            }
            _ => false,
        });
    !blocked
}

/// Whether an investigator may move into `loc`. Blocked when a
/// [`LocationConstant::InvestigatorMovementBlocked`] affects `loc` — the Parlor
/// 01115's unrevealed back.
///
/// Takes no investigator: the exemption filter is the enemy side's alone, and
/// the printed text names no investigator characteristic (*"**You** cannot
/// move into the Parlor"* is addressed to whoever is moving). Applied at both
/// of the Move action's gates — destination enumeration and its own
/// validate-first — so the barrier is enforced whether the player picks from
/// the menu or submits at the `apply` seam.
#[must_use]
pub fn investigator_can_enter_location(
    state: &GameState,
    cards: &CardRegistry,
    loc: LocationId,
) -> bool {
    !abilities_in_effect::any_reaching_location(state, cards, loc, |effect| {
        *effect == LocationConstant::InvestigatorMovementBlocked
    })
}

/// Where a card effect may move `investigator`: the locations in `scope`, in
/// location-id order, less the one they are at and those they can't enter.
///
/// `glossary/Move.md`: *"When an entity or game element moves, it cannot move to
/// its same (current) placement."* Whether they can enter one is
/// [`investigator_can_enter_location`].
///
/// Empty for an investigator who isn't active at a location, since they have
/// nowhere to move from.
///
/// [`Effect::MoveToLocation`](card_dsl::dsl::Effect::MoveToLocation) and the
/// check that it can change the game state both read this list. A card's native
/// condition that asks whether there is somewhere to go reads it too, so an
/// offer and the move it leads to can't disagree.
#[must_use]
pub fn legal_destinations(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
    scope: &LocationScope,
) -> Vec<LocationId> {
    let LocationScope {
        connecting,
        revealed,
        no_enemies,
        named,
        only,
    } = scope;
    let Some(here) = state
        .investigators
        .get(&investigator)
        .filter(|inv| inv.status == Status::Active)
        .and_then(|inv| inv.current_location)
    else {
        return Vec::new();
    };
    let connects = |to: LocationId| {
        state
            .locations
            .get(&here)
            .is_some_and(|from| from.connections.contains(&to))
    };
    let has_enemy = |at: LocationId| {
        state
            .enemies
            .values()
            .any(|enemy| enemy.current_location == Some(at))
    };
    state
        .locations
        .values()
        .filter(|loc| loc.id != here)
        .filter(|loc| !connecting || connects(loc.id))
        .filter(|loc| !revealed || loc.revealed)
        .filter(|loc| !no_enemies || !has_enemy(loc.id))
        .filter(|loc| named.as_ref().is_none_or(|name| loc.name == *name))
        .filter(|loc| {
            only.as_ref()
                .is_none_or(|filter| card_registry::card_matches(cards, &loc.code, filter))
        })
        .filter(|loc| investigator_can_enter_location(state, cards, loc.id))
        .map(|loc| loc.id)
        .collect()
}
