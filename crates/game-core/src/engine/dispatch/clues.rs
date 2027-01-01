//! An investigator's clues: how many they can spend, and the one way each of
//! gaining, placing and spending them happens.
//!
//! Discovering clues is the evaluator's `perform_discovery`, the resolve step
//! of a triggering condition; nothing here opens one.

use crate::engine::Cx;
use crate::event::Event;
use crate::state::{GameState, InvestigatorId, LocationId};

/// How many clues `investigator` can spend: those they hold, and 0 for one not
/// in the game.
///
/// Everything that offers a spend asks this: a clue cost, `Effect::SpendClues`
/// and a group's spend on the act.
pub(crate) fn spendable(state: &GameState, investigator: InvestigatorId) -> u8 {
    state
        .investigators
        .get(&investigator)
        .map_or(0, |inv| inv.clues)
}

/// How many clues `investigators` can [spend](spendable) between them.
pub(super) fn spendable_by_group(state: &GameState, investigators: &[InvestigatorId]) -> u32 {
    investigators
        .iter()
        .map(|id| u32::from(spendable(state, *id)))
        .sum()
}

/// Give `investigator` `count` clues from the token pool. Gaining 0 does nothing
/// and emits nothing.
///
/// Caller guarantees `investigator` is in the game.
pub(crate) fn gain(cx: &mut Cx, investigator: InvestigatorId, count: u8) {
    if count == 0 {
        return;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("gain: the caller guarantees the investigator is in the game");
    inv.clues = inv.clues.saturating_add(count);
    cx.events.push(Event::CluesGained {
        investigator,
        count,
    });
}

/// How many of up to `count` clues `investigator` would place on their
/// location, and which location: `None` when that is no clues, or they are
/// between locations.
///
/// Placing isn't spending, so this reads the clues they hold.
pub(crate) fn placeable(
    state: &GameState,
    investigator: InvestigatorId,
    count: u8,
) -> Option<(LocationId, u8)> {
    let inv = state.investigators.get(&investigator)?;
    let placed = count.min(inv.clues);
    inv.current_location
        .filter(|_| placed > 0)
        .map(|location| (location, placed))
}

/// Place up to `count` of `investigator`'s clues on their location, as one
/// placement. Does nothing and emits nothing when none are [`placeable`].
pub(crate) fn place(cx: &mut Cx, investigator: InvestigatorId, count: u8) {
    let Some((location, count)) = placeable(cx.state, investigator, count) else {
        return;
    };
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("place: an investigator with clues to place is in the game");
    inv.clues -= count;
    let on = cx
        .state
        .locations
        .get_mut(&location)
        .expect("place: an investigator's location is in play");
    on.clues = on.clues.saturating_add(count);
    let new_count = on.clues;
    cx.events.push(Event::CluesPlaced {
        investigator,
        location,
        count,
    });
    cx.events.push(Event::LocationCluesChanged {
        location,
        new_count,
    });
}

/// Spend `count` of `investigator`'s clues, returning them to the token pool,
/// or none if they can't [spend](spendable) that many. Returns whether they
/// were spent. Spending 0 does nothing and emits nothing.
///
/// Disrupting the Ritual 01148's ruling (<https://arkhamdb.com/card/01148>):
/// *"First you spend 1 clue by returning it to the token bank."*
#[must_use]
pub(crate) fn spend(cx: &mut Cx, investigator: InvestigatorId, count: u8) -> bool {
    if spendable(cx.state, investigator) < count {
        return false;
    }
    if count == 0 {
        return true;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("spend: an investigator with clues to spend is in the game");
    inv.clues -= count;
    cx.events.push(Event::CluesSpent {
        investigator,
        count,
    });
    true
}
