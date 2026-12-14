//! The damage and horror assigned to a card and not yet placed on it
//! (`GLOSSARY.md`, **Assign / Place**).

use std::collections::BTreeMap;

use game_core::engine::{ChoiceOption, HarmAmount};
use game_core::state::{CardInstanceId, GameState, InvestigatorId};

/// One card's part in the deals in progress.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardDeal {
    /// The damage and horror assigned to it and not yet placed, which every
    /// account sees.
    pub assigned: HarmAmount,
    /// Its option in the assign prompt this account answers, if it has one.
    pub offer: Option<ChoiceOption>,
}

/// What is assigned to each of `investigator`'s cards, their investigator card
/// included. A card with nothing assigned to it may be absent.
///
/// It adds up every deal in progress against them
/// ([`GameState::unplaced_assignments`]).
#[must_use]
pub fn assigned_harm(
    game: &GameState,
    investigator: InvestigatorId,
) -> BTreeMap<CardInstanceId, HarmAmount> {
    let mut assigned = BTreeMap::<CardInstanceId, HarmAmount>::new();
    let Some(inv) = game.investigators.get(&investigator) else {
        return assigned;
    };
    let investigator_card = inv.investigator_card.instance_id;
    for assignment in game.unplaced_assignments(investigator) {
        for (card, share) in assignment.by_card(investigator_card) {
            let harm = assigned.entry(card).or_default();
            *harm = harm.saturating_add(share);
        }
    }
    assigned
}
