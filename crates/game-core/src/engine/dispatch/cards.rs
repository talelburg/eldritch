//! Card-related dispatch handlers: deck management, drawing, mulligan,
//! resource grants, and card play.
//!
//! Game-start card handling lives in `setup`, drawing in `draw` and playing a
//! card in `play`. This module keeps the zone-exit, hand and resource helpers
//! that native cards call.

mod draw;
mod play;
mod setup;

pub(super) use draw::draw_one_with_deckout;
pub(in crate::engine) use draw::{draw_cards, draw_with_deckout, shuffle_player_deck};
pub(in crate::engine) use play::enter_asset_into_play;
pub(super) use play::{
    commence_play, dispose_play_from_hand, pay_play_cost, play_card, play_designator,
    resolve_play_target, resume_play_card,
};
pub(super) use setup::{
    is_weakness_code, mulligan_request, prompt_mulligan, replace_opening_hand_weaknesses,
    resume_mulligan, INITIAL_HAND_SIZE,
};
pub(in crate::engine) use setup::{resolve_drawn_weaknesses, resolve_weakness_entering_hand};

use crate::engine::Cx;
use crate::event::Event;
use crate::state::{CardCode, Deck, DiscardPile, InvestigatorId, Zone};

/// Discard one card chosen at random from `investigator`'s hand, emitting
/// [`Event::CardDiscarded`] (`from: Zone::Hand`) and returning the discarded
/// code. A no-op returning `None` if the hand is empty.
///
/// The random index is drawn through the engine RNG ([`RngState`](crate::rng::RngState)),
/// so it replays deterministically from `(seed, draws)`. Card-local natives reach it as
/// [`NativeCx::discard_random_from_hand`](crate::engine::NativeCx::discard_random_from_hand),
/// so they drive "discard at random from hand" without reaching into the
/// crate-private RNG (agenda 01105's random-discard branch).
///
/// # Panics
///
/// Panics if `investigator` vanishes from the state mid-call — the index draw
/// re-`get`s the investigator already checked present above, so this is a
/// state-corruption invariant, not a reachable input error (a missing
/// investigator returns `None` at the top).
pub(crate) fn discard_random_from_hand(
    cx: &mut Cx,
    investigator: InvestigatorId,
) -> Option<CardCode> {
    let inv = cx.state.investigators.get_mut(&investigator)?;
    if inv.hand.is_empty() {
        return None;
    }
    let idx = cx.state.rng.next_index(
        cx.state
            .investigators
            .get(&investigator)
            .expect("present")
            .hand
            .len(),
    );
    Some(discard_from_hand(cx, investigator, idx))
}

/// Discard the card at `hand_index` in `investigator`'s hand to their discard
/// pile, emitting [`Event::CardDiscarded`] (`from: Zone::Hand`), and return
/// its code.
///
/// # Panics
///
/// Panics if `investigator` is not in the state or `hand_index` is past the
/// end of their hand: every caller has just read the index from that hand.
pub(crate) fn discard_from_hand(
    cx: &mut Cx,
    investigator: InvestigatorId,
    hand_index: usize,
) -> CardCode {
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("discard_from_hand: the investigator is in the state");
    let card = inv.hand.remove(hand_index);
    inv.discard.push(card.clone());
    cx.events.push(Event::CardDiscarded {
        code: card.clone(),
        from: Zone::Hand,
        to: DiscardPile::Investigator(investigator),
    });
    card
}

/// Move the card `from` cards below the top of `deck` to `to` cards below the
/// top, shifting the cards between them by one (Scrying 01061 returns
/// the cards it looked at *"to the top of that deck in any order"*). Returns
/// whether it moved anything: an index past the bottom, or a missing
/// investigator, is a no-op.
///
/// No event announces it. The deck's order is hidden information, and an event
/// naming the moved card would put it in every player's log, while one naming
/// no card would announce nothing the activation hasn't.
pub(crate) fn move_card_in_deck(cx: &mut Cx, deck: Deck, from: usize, to: usize) -> bool {
    match deck {
        Deck::Investigator(id) => {
            let Some(inv) = cx.state.investigators.get_mut(&id) else {
                return false;
            };
            if from >= inv.deck.len() || to >= inv.deck.len() {
                return false;
            }
            let card = inv.deck.remove(from);
            inv.deck.insert(to, card);
        }
        Deck::Encounter => {
            let deck = &mut cx.state.encounter_deck;
            if from >= deck.len() || to >= deck.len() {
                return false;
            }
            let card = deck.remove(from).expect("index checked above");
            deck.insert(to, card);
        }
    }
    true
}

/// Move the card at `index` of `investigator`'s discard pile to their hand,
/// returning it, and emit [`Event::CardAddedToHandFromDiscard`] (Scavenging
/// 01073). `None`, and nothing moves, for an index past the pile's end or a
/// missing investigator.
pub(crate) fn add_discarded_card_to_hand(
    cx: &mut Cx,
    investigator: InvestigatorId,
    index: usize,
) -> Option<CardCode> {
    let inv = cx.state.investigators.get_mut(&investigator)?;
    if index >= inv.discard.len() {
        return None;
    }
    let card = inv.discard.remove(index);
    inv.hand.push(card.clone());
    cx.events.push(Event::CardAddedToHandFromDiscard {
        investigator,
        code: card.clone(),
    });
    Some(card)
}

/// Remove every card in `investigator`'s discard pile from the game, into
/// their own removed-from-game pile, and emit one
/// [`Event::DiscardPileRemovedFromGame`] naming them: Abandoned and Alone
/// 01015's *"remove all cards in your discard pile from the game."* A discard
/// pile holds only its investigator's own cards, so the owner routing the
/// leave-play router does is settled here by construction. An empty pile, or a
/// missing investigator, changes nothing and emits nothing.
///
/// The removal lasts only for the scenario. The ruling
/// (<https://arkhamdb.com/card/01015>): *"Remove cards from the game for the
/// duration of the current scenario only. They're still part of your deck
/// during this campaign."* Nothing carries a deck between scenarios: campaign
/// play is not modelled.
pub(crate) fn remove_discard_pile_from_game(cx: &mut Cx, investigator: InvestigatorId) {
    let Some(inv) = cx.state.investigators.get_mut(&investigator) else {
        return;
    };
    if inv.discard.is_empty() {
        return;
    }
    let cards = std::mem::take(&mut inv.discard);
    inv.removed_from_game.extend(cards.iter().cloned());
    cx.events.push(Event::DiscardPileRemovedFromGame {
        investigator,
        cards,
    });
}

/// Discard every resource in `investigator`'s resource pool and emit
/// [`Event::ResourcesDiscarded`] with the number discarded (Paranoia 01097:
/// *"Discard all your resources."*). A discard, neither a payment nor a move,
/// so [`Event::ResourcesPaid`] stays silent. An empty pool, or a missing
/// investigator, discards nothing and emits nothing.
pub(crate) fn discard_all_resources(cx: &mut Cx, investigator: InvestigatorId) {
    let Some(inv) = cx.state.investigators.get_mut(&investigator) else {
        return;
    };
    let discarded = std::mem::take(&mut inv.resources);
    if discarded == 0 {
        return;
    }
    cx.events.push(Event::ResourcesDiscarded {
        investigator,
        amount: discarded,
    });
}

/// Grant `amount` resources to `investigator`: saturating-add to the
/// wallet and emit [`Event::ResourcesGained`]. The resource-grant core
/// shared by the DSL `gain_resources` (called after target resolution)
/// and Upkeep step 4.4. No-op (no event) when `amount == 0`, matching
/// the existing `gain_resources` zero-amount behavior.
///
/// Caller guarantees `investigator` exists in `state.investigators`.
pub(crate) fn grant_resources(cx: &mut Cx, investigator: InvestigatorId, amount: u8) {
    if amount == 0 {
        return;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("grant_resources: caller guarantees investigator exists");
    inv.resources = inv.resources.saturating_add(amount);
    cx.events.push(Event::ResourcesGained {
        investigator,
        amount,
    });
}

#[cfg(test)]
mod resource_pool_tests {
    use super::*;
    use crate::state::{GameStateBuilder, InvestigatorId};
    use crate::test_support::{self, TEST_REGISTRIES};

    #[test]
    fn grant_resources_adds_to_wallet_and_emits() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .build();
        let before = state.investigators[&id].resources;
        let mut events = Vec::new();

        grant_resources(&mut Cx::for_test(&mut state, &mut events), id, 2);

        assert_eq!(state.investigators[&id].resources, before + 2);
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ResourcesGained { investigator, amount: 2 } if *investigator == id
        )));
    }

    #[test]
    fn grant_resources_zero_is_silent_noop() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .build();
        let before = state.investigators[&id].resources;
        let mut events = Vec::new();

        grant_resources(&mut Cx::for_test(&mut state, &mut events), id, 0);

        assert_eq!(state.investigators[&id].resources, before);
        assert!(events.is_empty());
    }

    /// Discarding empties the pool and announces the number discarded: a
    /// discard, not a payment, so `ResourcesPaid` stays silent.
    #[test]
    fn discard_all_resources_empties_the_pool_and_announces_it() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1).resources(3))
            .build();
        let mut events = Vec::new();

        discard_all_resources(&mut Cx::for_test(&mut state, &mut events), id);

        assert_eq!(state.investigators[&id].resources, 0);
        assert_eq!(
            events,
            vec![Event::ResourcesDiscarded {
                investigator: id,
                amount: 3,
            }]
        );
    }

    #[test]
    fn discard_all_resources_from_an_empty_pool_is_silent() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1).resources(0))
            .build();
        let mut events = Vec::new();

        discard_all_resources(&mut Cx::for_test(&mut state, &mut events), id);

        assert_eq!(state.investigators[&id].resources, 0);
        assert!(events.is_empty());
    }
}

#[cfg(test)]
mod discard_pile_removal_tests {
    use super::*;
    use crate::state::{GameStateBuilder, InvestigatorId};
    use crate::test_support::{self, TEST_REGISTRIES};

    /// The whole pile moves, in pile order, to the same investigator's
    /// removed-from-game pile, announced once.
    #[test]
    fn the_whole_discard_pile_moves_to_removed_from_game_with_one_event() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1).discard(["A", "B"]))
            .build();
        let mut events = Vec::new();

        remove_discard_pile_from_game(&mut Cx::for_test(&mut state, &mut events), id);

        let inv = &state.investigators[&id];
        assert!(inv.discard.is_empty());
        assert_eq!(
            inv.removed_from_game,
            vec![CardCode::new("A"), CardCode::new("B")]
        );
        assert_eq!(
            events,
            vec![Event::DiscardPileRemovedFromGame {
                investigator: id,
                cards: vec![CardCode::new("A"), CardCode::new("B")],
            }]
        );
    }

    #[test]
    fn an_empty_discard_pile_removes_nothing_and_is_silent() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1))
            .build();
        let mut events = Vec::new();

        remove_discard_pile_from_game(&mut Cx::for_test(&mut state, &mut events), id);

        assert!(state.investigators[&id].removed_from_game.is_empty());
        assert!(events.is_empty());
    }
}
