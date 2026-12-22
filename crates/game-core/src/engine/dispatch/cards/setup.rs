//! Game-start card handling: the opening hand's weaknesses set aside and
//! replaced (Rules Reference setup step 8), and the mulligan.

use card_dsl::card_data::{CardCode, CardMetadata};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::dispatch::cards::draw::{draw_cards, shuffle_player_deck};
use crate::engine::dispatch::{hand_pick, phases, prompt};
use crate::engine::outcome::{EngineOutcome, InputRequest, PickCount};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{GameState, InvestigatorId, MulliganFrame};

/// Starting hand size at scenario setup. Per the Rules Reference,
/// each investigator draws 5 cards before mulligan.
pub(in crate::engine::dispatch) const INITIAL_HAND_SIZE: u8 = 5;

/// Whether `code` is a weakness per `cards`. Returns `false` when the card
/// code has no metadata — so the engine's unit tests, whose test registry knows
/// no real card, behave as if no card is a weakness.
///
/// Three consumers: the opening-hand set-aside below, and the two discards that
/// may not choose a weakness — the upkeep hand-size discard
/// (`phases::hand_size_discard_count`) and the hand-discard cost
/// (`hand_discard_cost::candidates`).
/// Where a card goes when it leaves play is its owner's question, not this
/// one's.
pub(in crate::engine::dispatch) fn is_weakness_code(cards: &CardRegistry, code: &CardCode) -> bool {
    cards
        .metadata_for(code)
        .is_some_and(CardMetadata::is_weakness)
}

/// Replace weaknesses currently in `investigator`'s hand per Rules Reference
/// setup step 8: move each to `setaside` (emitting
/// [`Event::WeaknessSetAside`](crate::event::Event::WeaknessSetAside))
/// and draw replacements, looping until the hand holds no weakness or the
/// deck is exhausted.
///
/// # Contract
///
/// - Caller guarantees `investigator` exists in `cx.state.investigators`.
/// - The loop terminates: if the deck runs out mid-replacement, the call
///   returns without panic. The hand then holds no weakness — UNLESS the deck
///   exhausted on a replacement draw that was itself a weakness (RR's "replaced
///   by drawing another card" has no card left to draw). That needs a deck of
///   almost entirely weaknesses, which a legal deck never is; the guard exists
///   only so a pathological deck can't spin the loop forever.
/// - No metadata (a code the registry doesn't know):
///   `is_weakness_code` returns `false`, so this function is a no-op, which
///   is what the engine's unit tests rely on.
pub(in crate::engine::dispatch) fn replace_opening_hand_weaknesses(
    cx: &mut Cx,
    investigator: InvestigatorId,
) {
    loop {
        // Scan the hand for weakness indices. Collect before mutating.
        let weakness_indices: Vec<usize> = cx
            .state
            .investigators
            .get(&investigator)
            .expect("replace_opening_hand_weaknesses: investigator exists")
            .hand
            .iter()
            .enumerate()
            .filter(|(_, code)| is_weakness_code(cx.cards, code))
            .map(|(i, _)| i)
            .collect();

        if weakness_indices.is_empty() {
            break;
        }

        let n = weakness_indices.len();

        // Remove weaknesses high-to-low so earlier indices remain valid.
        // Codes are collected in reverse-removal order; reverse at the end
        // to restore hand-order before emitting events.
        let mut removed_codes: Vec<CardCode> = Vec::with_capacity(n);
        {
            let inv = cx
                .state
                .investigators
                .get_mut(&investigator)
                .expect("replace_opening_hand_weaknesses: investigator exists");
            for &i in weakness_indices.iter().rev() {
                let code = inv.hand.remove(i);
                inv.setaside.push(code.clone());
                removed_codes.push(code);
            }
        }
        removed_codes.reverse(); // restore hand order (lowest index first)

        for code in &removed_codes {
            cx.events.push(Event::WeaknessSetAside {
                investigator,
                code: code.clone(),
            });
        }

        // Draw replacements: draw_cards stops at deck end, so n_drawn ≤ n.
        draw_cards(
            cx,
            investigator,
            u8::try_from(n).expect("hand size fits u8 (≤ INITIAL_HAND_SIZE ≤ 8)"),
        );

        // Guard: if the deck is now empty we stop. Without this break the
        // loop could spin forever when replacements are themselves weaknesses
        // and the deck is exhausted.
        let deck_empty = cx
            .state
            .investigators
            .get(&investigator)
            .expect("replace_opening_hand_weaknesses: investigator exists")
            .deck
            .is_empty();
        if deck_empty {
            break;
        }
    }
}

/// Push a [`Continuation::Mulligan`](crate::state::Continuation::Mulligan)
/// frame over `remaining` and suspend on it, prompting `remaining[0]` to
/// mulligan. Used by `start_scenario` (first prompt) and [`resume_mulligan`]
/// (re-prompt after a queue pop). `remaining` must be non-empty; callers ensure
/// this.
pub(in crate::engine::dispatch) fn prompt_mulligan(
    cx: &mut Cx,
    remaining: Vec<InvestigatorId>,
) -> EngineOutcome {
    cx.state.continuations.push(MulliganFrame { remaining });
    prompt::suspend(cx.state, cx.cards)
}

/// What a [`MulliganFrame`] on top asks of `investigator`, its queue's head:
/// which of their hand cards to redraw, any number of them. Every card in hand
/// is a candidate ([`mulligan_candidates`]). One of the
/// [prompt table](prompt::request)'s helpers.
pub(in crate::engine::dispatch) fn mulligan_request(
    state: &GameState,
    cards: &CardRegistry,
    investigator: InvestigatorId,
) -> InputRequest {
    let candidates = mulligan_candidates(state, investigator);
    InputRequest::pick_multiple(
        "Mulligan: choose cards to redraw (an empty selection keeps your hand).",
        hand_pick::options(state, cards, investigator, &candidates),
        PickCount::up_to(candidates.len()),
    )
}

/// The mulligan's candidates: every card in `investigator`'s hand, in hand
/// order (the `Mulligan` glossary entry, *"any number of cards in his or her
/// opening hand"*).
fn mulligan_candidates(state: &GameState, investigator: InvestigatorId) -> Vec<u8> {
    hand_pick::candidates(state, investigator, |_| true)
}

/// Swap the hand cards at `sorted` (ascending, in-bounds, unique hand indices)
/// for fresh ones, per the three ordered steps of the Rules Reference `Mulligan`
/// glossary entry:
///
/// > These cards are set aside, and an equivalent number of cards are drawn and
/// > added to the player's starting hand. The set-aside cards are then shuffled
/// > back into the player's deck.
///
/// The set-aside step is what makes the redraw honest: the named cards are held
/// out of every zone while the replacements are drawn, so a card cannot be
/// redrawn as its own replacement. They return to the **deck**, never
/// through the discard pile.
///
/// The replacements come off the deck unshuffled because setup already shuffled
/// it (`start_scenario` shuffles before dealing the opening hand); the only
/// shuffle the mulligan itself owes is the one returning the set-aside cards.
/// [`draw_cards`] clamps to the deck size, so an investigator whose deck holds
/// fewer cards than they mulliganed ends with a smaller hand rather than a
/// panic — unreachable for a legal 30-card deck, and the rules have no card to
/// offer in that case either.
///
/// The mulligan-redraw weakness sweep ([`replace_opening_hand_weaknesses`]) runs
/// **after** the set-aside cards are back, matching the glossary's ordering: the
/// mulligan ends once the replacements are in hand, and step 8's replacement
/// draw is a later draw off the whole deck. Two consequences, both wanted — it
/// may draw a card this investigator just mulliganed (legal: that card is back
/// in the deck and this is no longer the mulligan draw), and it still has a deck
/// to draw from, where a sweep run before the cards returned could strand the
/// investigator a card short.
///
/// An empty `sorted` is a no-op: nothing is set aside, so there is nothing to
/// draw and nothing to shuffle back (a "keep my hand" mulligan leaves the deck
/// untouched, emitting no [`Event::DeckShuffled`]).
///
/// The cards are held in a local rather than in
/// [`investigator.setaside`](crate::state::Investigator::setaside), which the
/// opening-hand weakness path uses: that pile is flushed once the whole mulligan
/// loop drains (RR setup step 8, "upon completion of this step"), whereas the
/// glossary entry returns each player's cards within their own mulligan. Keeping
/// them local also leaves every zone consistent at the handler boundary.
///
/// Caller guarantees `investigator` exists in `cx.state.investigators` and that
/// every index in `sorted` is a valid hand position.
fn perform_mulligan_redraw(cx: &mut Cx, investigator: InvestigatorId, sorted: &[u32]) {
    if sorted.is_empty() {
        return;
    }
    let count = u8::try_from(sorted.len()).expect("sorted.len() <= hand.len() <= u8::MAX");

    // Set aside. Walk indices high-to-low so smaller positions stay valid as we
    // remove. The collected order doesn't matter: these cards go back to the
    // deck and are shuffled before anything can observe where they landed.
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("perform_mulligan_redraw: caller guarantees investigator exists");
    let mut set_aside: Vec<CardCode> = Vec::with_capacity(sorted.len());
    for &i in sorted.iter().rev() {
        set_aside.push(inv.hand.remove(i as usize));
    }

    // Draw the replacements off the deck, which setup already shuffled.
    draw_cards(cx, investigator, count);

    // Shuffle the set-aside cards back in. This closes the mulligan proper, so
    // it happens before the step-8 sweep below rather than after: the glossary
    // returns the cards as soon as the replacements are in hand, and any later
    // draw comes off the whole deck again.
    cx.state
        .investigators
        .get_mut(&investigator)
        .expect("perform_mulligan_redraw: caller guarantees investigator exists")
        .deck
        .extend(set_aside);
    shuffle_player_deck(cx, investigator);

    // RR setup step 8 applies to the mulligan redraw too: any weakness drawn as
    // a replacement is set aside and replaced again. A separate, later draw off
    // the restored deck — so it may legally turn up a card this investigator
    // just mulliganed, and (unlike a sweep run before the cards return) it still
    // has a deck to draw from.
    replace_opening_hand_weaknesses(cx, investigator);
}

/// Resume the setup mulligan loop, driving the top
/// [`Continuation::Mulligan`](crate::state::Continuation::Mulligan) frame.
///
/// The acting investigator is the frame's `remaining[0]` (Rules Reference p.16
/// player order) — the response carries no investigator. Validates the
/// `PickMultiple` selection: each [`OptionId`](crate::engine::OptionId) names
/// one of the hand cards [`mulligan_request`] offered, none twice. On success the three steps of the
/// Rules Reference `Mulligan` glossary entry run in order — "These cards are
/// **set aside**, and an equivalent number of cards are **drawn** and added to
/// the player's starting hand. The set-aside cards are **then shuffled back**
/// into the player's deck." — so a mulliganed card can never turn up among its
/// own replacements. The cards go back to the deck, never through the
/// discard pile. Then emit [`Event::MulliganPerformed`] and pop the queue
/// front. When the queue drains, [`phases::after_mulligans`] leads on to the
/// scenario's setup, or begins round 1 where none is to run.
/// Otherwise re-prompt the next investigator. Rejections leave state and events
/// untouched.
pub(in crate::engine::dispatch) fn resume_mulligan(
    cx: &mut Cx,
    response: &InputResponse,
) -> EngineOutcome {
    let remaining = cx
        .state
        .continuations
        .top_expect::<MulliganFrame>()
        .remaining
        .clone();
    let investigator = remaining[0];

    let InputResponse::PickMultiple { selected } = response else {
        return EngineOutcome::Rejected {
            reason: format!(
                "ResolveInput: setup mulligan expects InputResponse::PickMultiple, got {response:?}",
            )
            .into(),
        };
    };
    // ---- validate (state untouched on any failure) ----
    let candidates = mulligan_candidates(cx.state, investigator);
    let indices = match hand_pick::picked(selected, &candidates, "Mulligan") {
        Ok(indices) => indices,
        Err(rejected) => return rejected,
    };
    let mut sorted: Vec<u32> = indices.iter().copied().map(u32::from).collect();
    sorted.sort_unstable();

    // ---- mutate ----
    let redrawn_count =
        u8::try_from(indices.len()).expect("indices.len() <= hand.len() <= u8::MAX in practice");
    perform_mulligan_redraw(cx, investigator, &sorted);
    cx.events.push(Event::MulliganPerformed {
        investigator,
        redrawn_count,
    });

    // ---- advance the queue ----
    let mut remaining = remaining;
    remaining.remove(0);
    // Pop the current Mulligan frame (validated above; it is the top frame).
    cx.state.continuations.pop_expect::<MulliganFrame>();
    if remaining.is_empty() {
        // All mulligans complete. Flush every investigator's set-aside
        // weaknesses back into their deck (RR setup step 8: "Upon completion
        // of this step, shuffle each of these weakness cards back into its
        // owner's deck."). Drain `setaside` into `deck` and reshuffle.
        // Process in deterministic id order.
        let mut ids_with_setaside: Vec<InvestigatorId> = cx
            .state
            .investigators
            .iter()
            .filter(|(_, inv)| !inv.setaside.is_empty())
            .map(|(id, _)| *id)
            .collect();
        ids_with_setaside.sort_unstable();
        for id in ids_with_setaside {
            let cards: Vec<CardCode> = cx
                .state
                .investigators
                .get_mut(&id)
                .expect("id from investigators")
                .setaside
                .drain(..)
                .collect();
            cx.state
                .investigators
                .get_mut(&id)
                .expect("id from investigators")
                .deck
                .extend(cards);
            shuffle_player_deck(cx, id);
        }

        phases::after_mulligans(cx)
    } else {
        prompt_mulligan(cx, remaining)
    }
}
