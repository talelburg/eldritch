//! The damage and horror assigned to a card and not yet placed on it
//! (`GLOSSARY.md`, **Assign / Place**).

use std::collections::BTreeMap;

use game_core::state::{CardInstanceId, Continuation, GameState, InvestigatorId};

/// The damage and horror assigned to one card and not yet placed on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssignedHarm {
    /// The damage.
    pub damage: u8,
    /// The horror.
    pub horror: u8,
}

/// What is assigned to each of `investigator`'s cards, their investigator card
/// included. A card with nothing assigned to it may be absent.
///
/// It adds up every deal in progress against them, since one can interrupt
/// another between its assignment and its placement. A deal's frame holds its
/// assignment only until the placement (ADR 0009).
#[must_use]
pub fn assigned_harm(
    game: &GameState,
    investigator: InvestigatorId,
) -> BTreeMap<CardInstanceId, AssignedHarm> {
    let mut assigned = BTreeMap::<CardInstanceId, AssignedHarm>::new();
    let Some(inv) = game.investigators.get(&investigator) else {
        return assigned;
    };
    let investigator_card = inv.investigator_card.instance_id;
    for frame in &game.continuations {
        let Continuation::DealDamage(deal) = frame else {
            continue;
        };
        if deal.investigator != investigator {
            continue;
        }
        let shares = &deal.assignment;
        let damage = shares.asset_damage.iter().map(|(card, n)| (*card, *n));
        for (card, n) in damage.chain([(investigator_card, shares.investigator_damage)]) {
            let harm = assigned.entry(card).or_default();
            harm.damage = harm.damage.saturating_add(n);
        }
        let horror = shares.asset_horror.iter().map(|(card, n)| (*card, *n));
        for (card, n) in horror.chain([(investigator_card, shares.investigator_horror)]) {
            let harm = assigned.entry(card).or_default();
            harm.horror = harm.horror.saturating_add(n);
        }
    }
    assigned
}
