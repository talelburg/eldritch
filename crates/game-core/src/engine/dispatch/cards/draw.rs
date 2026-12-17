//! Drawing from a player deck: the structural draw, the shuffle, and the
//! empty-deck rule that reshuffles the discard pile and deals the deck-out
//! horror.

use std::cmp;

use crate::engine::dispatch::cards::setup::resolve_drawn_weaknesses;
use crate::engine::dispatch::combat;
use crate::engine::outcome::EngineOutcome;
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{DamageSource, InvestigatorId};

/// Fisher-Yates shuffle of the named investigator's deck using the
/// shared deterministic RNG. Every shuffle of a player deck goes through here.
///
/// Emits [`Event::DeckShuffled`] iff the deck had at least 2 cards
/// (a 0- or 1-card deck has nothing to permute).
pub(in crate::engine) fn shuffle_player_deck(cx: &mut Cx, investigator: InvestigatorId) {
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
            "shuffle_player_deck: investigator {investigator:?} is not in the investigators map; \
             this is a state-corruption invariant violation"
        )
        });
    if cx.state.rng.shuffle(&mut inv.deck) {
        cx.events.push(Event::DeckShuffled { investigator });
    }
}

/// Draw up to `count` cards from the named investigator's deck top
/// into their hand. Stops early (without panic) if the deck runs out
/// — this helper is just the structural move; reshuffle / horror
/// penalty logic for an empty deck lives in [`draw_with_deckout`],
/// which every in-play draw (the Draw action, Upkeep step 4.4, and
/// [`Effect::DrawCards`](card_dsl::dsl::Effect::DrawCards)) goes through.
/// Direct callers are the setup / mulligan paths, where the deck
/// cannot empty and the deck-out rule does not apply.
///
/// Emits a single [`Event::CardsDrawn`] with the actually-drawn
/// count, even if that's zero. A zero-count draw is informative for
/// consumers tracking the attempt.
pub(in crate::engine) fn draw_cards(cx: &mut Cx, investigator: InvestigatorId, count: u8) {
    let drawn = move_deck_top_to_hand(cx, investigator, count);
    cx.events.push(Event::CardsDrawn {
        investigator,
        count: drawn,
    });
}

/// Move up to `count` cards from the deck top to the hand, returning how
/// many actually moved. The structural half of [`draw_cards`], factored
/// out so [`draw_with_deckout`] can span a mid-draw reshuffle with a
/// single [`Event::CardsDrawn`] (RR: "when a player draws two or more
/// cards as the result of a single ability or game step, those cards are
/// drawn simultaneously").
fn move_deck_top_to_hand(cx: &mut Cx, investigator: InvestigatorId, count: u8) -> u8 {
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "draw_cards: investigator {investigator:?} is not in the investigators map; \
             this is a state-corruption invariant violation"
            )
        });
    let drawn = cmp::min(count as usize, inv.deck.len());
    // Cards are drawn from the deck front (top). Splice out the first
    // `drawn` cards in order and append to hand.
    let drawn_cards: Vec<_> = inv.deck.drain(..drawn).collect();
    inv.hand.extend(drawn_cards);
    // `drawn` ≤ `count: u8`, so the cast can't overflow.
    u8::try_from(drawn).expect("drawn <= count <= u8::MAX")
}

/// Reshuffle the discard pile back into the deck for the named
/// investigator. Used by [`draw`](actions::draw::handle) when the deck runs empty. Drains
/// `discard` into `deck`, then calls [`shuffle_player_deck`] (which
/// emits [`Event::DeckShuffled`] when ≥ 2 cards land in the deck).
fn reshuffle_discard_into_deck(cx: &mut Cx, investigator: InvestigatorId) {
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .unwrap_or_else(|| {
            unreachable!(
                "reshuffle_discard_into_deck: investigator {investigator:?} is not in the \
             investigators map; this is a state-corruption invariant violation"
            )
        });
    let cards: Vec<_> = inv.discard.drain(..).collect();
    inv.deck.extend(cards);
    shuffle_player_deck(cx, investigator);
}

/// Draw one card for `investigator`, applying the empty-deck rule.
/// Thin wrapper over [`draw_with_deckout`] for the single-card callers
/// (the `Draw` action and Upkeep step 4.4).
///
/// Caller guarantees `investigator` exists in `state.investigators`.
#[must_use = "a deck-out draw may push frames: return its outcome (ADR 0003)"]
pub(in crate::engine::dispatch) fn draw_one_with_deckout(
    cx: &mut Cx,
    investigator: InvestigatorId,
) -> EngineOutcome {
    draw_with_deckout(cx, investigator, 1)
}

/// Draw `count` cards for `investigator`, applying the empty-deck rule
/// (`data/rules-reference/rules/glossary/Drawing_Cards.md`):
///
/// > If a deck empties middraw, reset the deck and complete the draw.
///
/// > If an investigator with an empty investigator deck needs to draw a
/// > card, that investigator shuffles his or her discard pile back into
/// > his or her deck, then draws the card, and upon completion of the
/// > entire draw takes one horror.
///
/// So the horror is **once per draw**, on completion, however many
/// times the deck emptied along the way — not once per card. The
/// whole draw emits a single [`Event::CardsDrawn`] with the total,
/// matching the rule that the cards are drawn simultaneously.
///
/// The deck-out reading inherited from the `Draw` action is unchanged:
/// horror fires on any would-draw-from-empty, and a zero-card discard
/// is not shuffled back (`glossary/Discard_Piles.md`: "any ability that
/// would shuffle a discard pile of zero cards back into a deck does not
/// shuffle the deck"), so deck and discard both empty means no card,
/// no shuffle, but still the horror.
///
/// Every in-play draw routes here: the `Draw` action, Upkeep step 4.4,
/// and [`Effect::DrawCards`](card_dsl::dsl::Effect::DrawCards) (Guts 01089
/// and the other three Core skills). The setup / mulligan paths
/// deliberately do not — they use [`draw_cards`].
///
/// **Tail position** (ADR 0003): the deck-out horror is dealt through
/// [`combat::deal_harm`], and a drawn weakness's Revelation is pushed beneath
/// it, so a caller returns the outcome and puts no work after the call.
///
/// Caller guarantees `investigator` exists in `state.investigators`.
#[must_use = "a deck-out draw may push frames: return its outcome (ADR 0003)"]
pub(in crate::engine) fn draw_with_deckout(
    cx: &mut Cx,
    investigator: InvestigatorId,
    count: u8,
) -> EngineOutcome {
    let mut drawn: u8 = 0;
    let mut deck_ran_out = false;
    // The draw appends to the hand, so the cards it adds start here.
    let first_drawn = cx
        .state
        .investigators
        .get(&investigator)
        .expect("draw_with_deckout: caller guarantees investigator exists")
        .hand
        .len();
    while drawn < count {
        let inv = cx
            .state
            .investigators
            .get(&investigator)
            .expect("draw_with_deckout: caller guarantees investigator exists");
        if inv.deck.is_empty() {
            // "Needs to draw a card" with an empty deck: the horror is
            // owed regardless of whether the reshuffle can supply cards.
            deck_ran_out = true;
            if inv.discard.is_empty() {
                // Nothing left anywhere — stop short of `count`.
                break;
            }
            reshuffle_discard_into_deck(cx, investigator);
        }
        let moved = move_deck_top_to_hand(cx, investigator, count - drawn);
        if moved == 0 {
            // The deck is non-empty by here, so this cannot happen. It is a
            // `break` rather than a panic only because the alternative failure
            // mode is an infinite loop: a wrong draw count is recoverable,
            // a hung engine is not.
            break;
        }
        drawn += moved;
    }
    cx.events.push(Event::CardsDrawn {
        investigator,
        count: drawn,
    });
    // RR Weakness keyword: a weakness drawn during play reveals + resolves.
    // Setup's opening-hand draw uses `draw_cards` directly, so it is
    // unaffected (it sets aside instead).
    //
    // **Kept narrowing: the deck-out horror comes first.** The weaknesses'
    // frames go on the stack *before* the deck-out horror's deal frame, so the
    // deal sits on top and resolves first: the horror is part of "completion of
    // the entire draw", and a Revelation that follows it sees the post-horror
    // state. Only the synchronous `CardRevealed` announcements precede the
    // horror; the Revelations resolve after it. If the horror defeats the
    // drawer, elimination takes a resolving weakness off its frame (ADR 0002).
    let outcome = resolve_drawn_weaknesses(cx, investigator, first_drawn);
    if outcome != EngineOutcome::Done {
        return outcome;
    }
    if deck_ran_out {
        return combat::deal_harm(cx, investigator, 0, 1, DamageSource::EmptyDeck, false);
    }
    EngineOutcome::Done
}

#[cfg(test)]
mod draw_with_deckout_tests {
    use super::*;
    use crate::state::{Continuation, GameState, GameStateBuilder, InvestigatorId};
    use crate::test_support::{self, TEST_REGISTRIES};

    /// The deck-out horror is dealt, not placed: the draw's tail is one
    /// `DealDamage` frame for 1 horror, so the assign prompt and both damage
    /// conditions run before anything lands.
    fn assert_deals_one_deckout_horror(state: &GameState, id: InvestigatorId) {
        let deals: Vec<_> = state
            .continuations
            .iter()
            .filter(|c| matches!(c, Continuation::DealDamage(_)))
            .collect();
        assert_eq!(deals.len(), 1, "one deal for the whole draw: {deals:?}");
        test_support::assert_deal(state.continuations.top(), id, 0, 1);
        assert_eq!(
            state.investigators[&id].horror(),
            0,
            "dealt, not yet placed"
        );
    }

    #[test]
    fn draw_one_with_deckout_empty_deck_reshuffles_and_deals_horror() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(test_support::seat(1).discard(["filler0", "filler1"]))
            .build();
        let hand_before = state.investigators[&id].hand.len();
        let mut events = Vec::new();

        let out = draw_one_with_deckout(&mut Cx::for_test(&mut state, &mut events), id);

        assert_eq!(out, EngineOutcome::Done);
        assert_eq!(
            state.investigators[&id].hand.len(),
            hand_before + 1,
            "drew 1"
        );
        assert_deals_one_deckout_horror(&state, id);
    }

    /// Regression for #636: a multi-card draw that empties the deck partway
    /// through completes the full count — "If a deck empties middraw, reset the
    /// deck and complete the draw" — and takes the horror **once**, on
    /// completion of the entire draw, not once per emptied deck.
    #[test]
    fn draw_with_deckout_completes_the_count_across_a_midway_reshuffle() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(
                test_support::seat(1)
                    .deck(["filler0"])
                    .discard(["filler1", "filler2", "filler3"]),
            )
            .build();
        let hand_before = state.investigators[&id].hand.len();
        let mut events = Vec::new();

        let outcome = draw_with_deckout(&mut Cx::for_test(&mut state, &mut events), id, 3);
        assert!(matches!(outcome, EngineOutcome::Done), "{outcome:?}");

        let inv = &state.investigators[&id];
        assert_eq!(inv.hand.len(), hand_before + 3, "drew the full count");
        assert_eq!(inv.deck.len(), 1, "1 + 3 cards, 3 of them drawn");
        assert!(inv.discard.is_empty(), "discard shuffled back in");
        // Exactly 1 horror for the whole draw: one deal, not one per card.
        assert_deals_one_deckout_horror(&state, id);
        // Drawn simultaneously ⇒ one event carrying the whole count, even
        // though the reshuffle split the move into two hops.
        crate::assert_event_count!(events, 1, Event::CardsDrawn { .. });
        crate::assert_event!(events, Event::CardsDrawn { count: 3, .. });
    }

    /// The ordinary case is untouched: enough cards in the deck means no
    /// reshuffle and no horror.
    #[test]
    fn draw_with_deckout_on_a_stocked_deck_neither_reshuffles_nor_takes_horror() {
        let id = InvestigatorId(1);
        let mut state = GameStateBuilder::default()
            .with_registries(TEST_REGISTRIES)
            .with_seat(
                test_support::seat(1)
                    .deck(["filler0", "filler1", "filler2"])
                    .discard(["filler3"]),
            )
            .build();
        let hand_before = state.investigators[&id].hand.len();
        let mut events = Vec::new();

        let out = draw_with_deckout(&mut Cx::for_test(&mut state, &mut events), id, 2);
        assert_eq!(out, EngineOutcome::Done);
        assert!(
            state.continuations.top().is_none(),
            "no deck-out, no deal frame"
        );

        let inv = &state.investigators[&id];
        assert_eq!(inv.hand.len(), hand_before + 2, "drew 2");
        assert_eq!(inv.deck.len(), 1);
        assert_eq!(inv.discard.len(), 1, "discard untouched");
        assert_eq!(inv.horror(), 0, "no deck-out, no horror");
        crate::assert_no_event!(events, Event::DeckShuffled { .. });
        crate::assert_no_event!(events, Event::HorrorPlacedOnInvestigator { .. });
        crate::assert_event!(events, Event::CardsDrawn { count: 2, .. });
    }
}
