//! Playing a card from hand: its resource cost, the play pipeline from
//! commencing the play to placing the card, and an asset entering play.

use card_dsl::card_data::{CardCode, CardMetadata, CardType};
use card_dsl::dsl::{Ability, ActionDesignator, Effect, Trigger};

use crate::card_registry::CardRegistry;
use crate::engine::dispatch::actions::take::{self, ActionDescription};
use crate::engine::dispatch::emit::TimingEvent;
use crate::engine::dispatch::legality::PlayCheckResult;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{emit, legality, slots, threat_area, PlayDestination};
use crate::engine::enumerate::PlaySource;
use crate::engine::evaluator::{self, EvalContext};
use crate::engine::outcome::EngineOutcome;
use crate::engine::{board, Cx};
use crate::event::Event;
use crate::state::{
    ActionResume, AssetEntry, CardInPlay, DiscardPile, InvestigatorId, Owner, PlayFromHandFrame,
    Zone,
};

/// Pay `code`'s printed resource cost for `investigator` (RR p.22, Initiation
/// Sequence): saturating-subtract the cost from the wallet and emit
/// [`Event::ResourcesPaid`]. A 0-cost card is a no-op (no event), mirroring
/// [`grant_resources`](crate::engine::dispatch::cards::grant_resources)'s zero-amount
/// behavior. The cost is read from the registry by `code`; absent metadata or a
/// 0 cost pays nothing.
///
/// The caller has already validated affordability
/// (`initiation::play_cost_payable`), so the `saturating_sub` never silently
/// underflows a real shortfall — it's belt-and-suspenders. That check is also
/// what keeps the `u8::try_from(...).unwrap_or(0)` below honest: the two
/// non-numeric costs — a `"–"` (`None`) and an X (`Some(-2)`) — are both
/// rejected there, so neither reaches this function to be charged as free.
///
/// Caller guarantees `investigator` exists in `state.investigators`.
pub(in crate::engine::dispatch) fn pay_play_cost(
    cx: &mut Cx,
    investigator: InvestigatorId,
    code: &CardCode,
) {
    let cost = cx
        .cards
        .metadata_for(code)
        .and_then(CardMetadata::play_cost)
        .and_then(|c| u8::try_from(c).ok())
        .unwrap_or(0);
    if cost == 0 {
        return;
    }
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("pay_play_cost: caller guarantees investigator exists");
    inv.resources = inv.resources.saturating_sub(cost);
    cx.events.push(Event::ResourcesPaid {
        investigator,
        amount: cost,
    });
}

/// Resolve the card's destination + abilities via the registry, or
/// produce the appropriate rejection.
///
/// Split out so [`play_card`] stays under the function-size lint —
/// and because the registry-side validations are conceptually
/// separate from the state-side prefix.
pub(in crate::engine::dispatch) fn resolve_play_target(
    registry: &CardRegistry,
    code: &CardCode,
) -> Result<(PlayDestination, &'static [Ability], bool, CardType), EngineOutcome> {
    let Some(metadata) = registry.metadata_for(code) else {
        return Err(EngineOutcome::Rejected {
            reason: format!("PlayCard: unknown card code {code}").into(),
        });
    };
    let is_fast = metadata.is_fast();
    let card_type = metadata.card_type();
    let destination = match card_type {
        CardType::Asset => PlayDestination::InPlay,
        CardType::Event => PlayDestination::Discard,
        other => {
            return Err(EngineOutcome::Rejected {
                reason: format!(
                    "PlayCard: card_type {other:?} is not playable from hand (card {code})",
                )
                .into(),
            });
        }
    };
    let Some(abilities) = registry.abilities_for(code) else {
        return Err(EngineOutcome::Rejected {
            reason: format!(
                "PlayCard: card {code} has no effect implementation; the deck-import \
                 gate refuses decks containing unimplemented cards at scenario start.",
            )
            .into(),
        });
    };
    Ok((destination, abilities, is_fast, card_type))
}

/// Handler for `TurnAction::PlayCard`.
///
/// Validates the standard player-action prefix, looks up the card's
/// metadata and abilities via the apply's card registry, routes
/// the card to its destination zone based on its
/// [`CardType`](card_dsl::card_data::CardType), and runs every
/// [`Trigger::OnPlay`] ability through the DSL evaluator.
///
/// # Timing gate
///
/// The gate branches on `is_fast` (from [`CardMetadata`](card_dsl::card_data::CardMetadata))
/// and [`CardType`](card_dsl::card_data::CardType), per Rules Reference p. 11:
///
/// - **Non-Fast cards** (asset or event without the ⚡ icon): require
///   Investigation phase + the active investigator. The standard
///   "your turn, your action" constraint.
///
/// - **Fast events** (Rules Reference p. 11: *"A fast event card may be
///   played from a player's hand any time its play instructions
///   specify"*): permitted when `active_during_investigation` OR when
///   the top open window admits Fast plays. Any eligible investigator in a
///   permissive window qualifies, unless the card says "Play only during
///   your turn" (below).
///
/// - **Fast assets** (Rules Reference p. 11: *"A fast asset may be
///   played by an investigator during any player window on his or her
///   turn"*): the "his or her turn" clause restricts to the **owner**,
///   modeled as the active investigator. Permitted when
///   `active_during_investigation` OR when the owner is the active
///   investigator AND the top open window permits them. Non-owner plays
///   remain illegal even in a permissive window.
///
/// - **"Play only during your turn"** (Working a Hunch 01037: *"Fast. Play
///   only during your turn."*), read from
///   [`CardMetadata::play_only_during_turn`](card_dsl::card_data::CardMetadata::play_only_during_turn):
///   a Fast asset or event with this clause is permitted only when
///   `active_during_investigation`, never in an out-of-turn permissive window.
///
/// Other card-level play constraints ("Play only if …") are **not**
/// enforced by this gate; they are a per-card concern.
///
/// # Ordering
///
/// [`Event::PlayCommenced`] fires first (the play *causes* any on-play
/// effects, so it's correct for the play event to precede the
/// effects' own events in the stream), and the card leaves hand with it
/// (RR Appendix I step 3). Then the [`Trigger::OnPlay`]
/// abilities are `push_effect`'d for the global `drive` loop beneath a
/// [`PlayFromHand`](crate::state::Continuation::PlayFromHand) frame
/// that holds the card; when that effect pops, the frame's
/// disposal places it — into `cards_in_play` for assets, or into `discard`
/// (with an emitted [`Event::CardDiscarded`]) for events, or the deck's bottom
/// when the owner's cards redirect it ([`Event::CardPlacedOnBottomOfDeck`],
/// Wendy's Amulet 01014). Only then, at step 4,
/// is the completed play announced to the timing system as
/// `TimingEvent::CardPlayed` (Heirloom of Hyperborea 01012); the step-3
/// [`Event::PlayCommenced`] is the log entry, not that announcement.
///
/// # State-mutation contract
///
/// A mid-resolution reject here (an `OnPlay` effect returning non-`Done`
/// after [`Event::PlayCommenced`] and earlier effects have committed) is
/// rolled back at the `apply` boundary — see [`apply`](crate::engine::apply)'s
/// "Handler contract". No per-handler rollback is needed.
pub(in crate::engine::dispatch) fn play_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    source: PlaySource,
) -> EngineOutcome {
    let PlayCheckResult { abilities, is_fast } =
        match legality::check_play_card(cx.state, cx.cards, investigator, source) {
            Ok(r) => r,
            Err(reason) => return EngineOutcome::Rejected { reason },
        };
    // The code is re-read from state here so we don't pass it through
    // the result (avoiding the lifetime question). The validator already
    // confirmed the source holds a card and the investigator exists.
    let code: CardCode = source
        .card(
            cx.state
                .investigators
                .get(&investigator)
                .expect("checked in validator"),
        )
        .expect("checked in validator")
        .clone();

    // Mutate. A fast play is not an action (`glossary/Fast.md`: *"A fast card
    // does not cost an action to be played and is not played using the "Play"
    // action."*), so it pays its resource cost, commences and resolves at once.
    if is_fast {
        pay_play_cost(cx, investigator, &code);
        let card = commence_play(cx, investigator, source);
        return complete_play(cx, investigator, card);
    }
    // A non-fast play is taken as an action: the step pays its one action, and
    // provokes attacks of opportunity before the play completes on resume. Its
    // hook pays the resource cost (RR p.22, before any attack resolves)
    // and commences the play: `Event::PlayCommenced` is logged and the card leaves hand
    // to ride the frames until it is placed (RR Appendix I step 3 → 4). The
    // card itself rides the `ActionResolution` frame through the attacks.
    let description = ActionDescription::play(code.clone(), play_designator(abilities).cloned());
    take::take(cx, investigator, &description, |cx| {
        pay_play_cost(cx, investigator, &code);
        let card = commence_play(cx, investigator, source);
        Ok(ActionResume::PlayCard { card: Some(card) })
    })
}

/// Move the asset **instance** `card` into `investigator`'s play area (RR
/// Appendix I step 4, "placed in play"): push it to `cards_in_play` and, for a
/// card played from hand, announce the completed play (`CardPlayed`) and its
/// entering play (`EnteredPlay`). The emit outcomes are intentionally
/// discarded — the frame driving this call is already popped, so the `drive`
/// loop opens any after-enters-play reaction window (Research Librarian 01032)
/// itself. Called by `slots::enter_asset_making_room` once the asset's slots are
/// clear, whether that took a discard or not. The caller owns the card
/// (it left hand at step 3), so there is no hand lookup here to go stale.
///
/// **Takes the instance, not a code.** A play from hand mints one on the
/// way in and a take-control moves the one already on the board, and only the
/// second of those has anything to preserve — Lita Chantler 01117 keeps her
/// accumulated damage and horror, her uses and her usage counters as she changes
/// hands. Minting here would re-create her instead.
pub(in crate::engine) fn enter_asset_into_play(
    cx: &mut Cx,
    investigator: InvestigatorId,
    card: CardInPlay,
    entry: AssetEntry,
) {
    let instance = card.instance_id;
    let code = card.code.clone();
    cx.state
        .investigators
        .get_mut(&investigator)
        .expect("enter_asset_into_play: investigator present")
        .cards_in_play
        .push(card);
    // Only a card that was out of play enters it. A card whose control changed
    // was already in play and stays there, so announcing it would fire every
    // after-enters-play reaction a second time.
    if entry == AssetEntry::PlayedFromHand {
        // The play is complete (Appendix I step 4). Queued first so that
        // `EnteredPlay`'s sequence, pushed above it, resolves first.
        emit::queue_event(cx, &TimingEvent::CardPlayed { investigator, code });
        emit::queue_event(
            cx,
            &TimingEvent::EnteredPlay {
                instance,
                controller: investigator,
            },
        );
    }
}

/// Dispose of a [`PlayFromHand`](crate::state::Continuation::PlayFromHand) frame
/// once its pushed `OnPlay`/`OnEvent` effect has popped — RR
/// Appendix I step 4, where the card "is regarded as played (and placed in play,
/// or in its owner's discard pile if it's an event)". Is handed the frame owned
/// (ADR 0025), which takes the card off the stack, then places the card by destination: an **event** goes
/// to its owner's discard pile, or the bottom of their deck under Wendy's Amulet
/// 01014 ([`place_played_event`]), an **asset** is minted into play and announced via
/// `EnteredPlay`. Either way the completed play is then announced via
/// `CardPlayed` (Heirloom of Hyperborea 01012). Because the frame is off the
/// stack *before* `queue_event`, a reaction window the latter queues (Research
/// Librarian 01032) lands on top and the drive loop opens it — no manual window
/// open, no second stage. Returns `Done` (disposal never awaits input); a
/// missing-registry re-derive surfaces as `Rejected`.
///
/// The frame holds no card when something else already placed it: elimination's
/// sweep removed it from the game (RR p.10 step 1), or
/// [`Effect::AttachSelfToLocation`](card_dsl::dsl::Effect::AttachSelfToLocation)
/// re-homed it (Barricade 01038). Either way there is nothing left to place and
/// dropping the frame is the whole disposal, with no `CardPlayed` announced.
pub(in crate::engine::dispatch) fn dispose_play_from_hand(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, dispose_play_from_hand_owned)
}

/// [`dispose_play_from_hand`] on the frame it was handed (ADR 0025).
fn dispose_play_from_hand_owned(cx: &mut Cx, frame: PlayFromHandFrame) -> Step<PlayFromHandFrame> {
    let PlayFromHandFrame { investigator, card } = frame;
    let Some(card) = card else {
        return Step::Done(EngineOutcome::Done);
    };

    let destination = match resolve_play_target(cx.cards, &card) {
        Ok((destination, _abilities, _is_fast, _card_type)) => destination,
        // Unreachable post-play (this code already resolved at play time).
        // Nothing has changed yet, so the frame goes back holding its card
        // rather than stranding it, and the reject surfaces loudly.
        Err(EngineOutcome::Rejected { reason }) => {
            let frame = PlayFromHandFrame {
                investigator,
                card: Some(card),
            };
            return Step::Reject(frame, reason);
        }
        Err(outcome) => return Step::Done(outcome),
    };

    let outcome = match destination {
        PlayDestination::Discard => {
            place_played_event(cx, investigator, card.clone());
            // The play is complete (Appendix I step 4): announced in tail
            // position (ADR 0003).
            emit::queue_event(
                cx,
                &TimingEvent::CardPlayed {
                    investigator,
                    code: card,
                },
            );
            EngineOutcome::Done
        }
        PlayDestination::InPlay => {
            // Play from hand mints the instance here, at the door: the card is
            // its owner's, so the mint carries that ownership in.
            let instance =
                threat_area::new_in_play_instance(cx, card, Owner::Investigator(investigator));
            slots::enter_asset_making_room(cx, investigator, instance, AssetEntry::PlayedFromHand)
        }
    };
    Step::Done(outcome)
}

/// Push a [`PlayFromHand`](crate::state::Continuation::PlayFromHand) frame
/// holding `card` and the card's `OnPlay` effects for the drive loop — the tail
/// shared by the fast path (inline) and the non-fast path (parked on an
/// [`ActionResolution`](crate::state::Continuation::ActionResolution) frame and
/// resumed after the `AoO` loop). Re-derives the `OnPlay` abilities from
/// the registry by code. The drive loop resolves the `OnPlay` effect, then
/// disposes of the card via `dispose_play_from_hand` (event → discard; asset →
/// enter play).
///
/// **Disposal strictly after the whole `OnPlay` effect is the rule for an
/// attaching event, not just tidiness.** Barricade 01038's `OnPlay` is
/// `Effect::AttachSelfToLocation`, and the official FAQ fixes when such an
/// event finishes: *"An event that attaches to another card is considered
/// 'resolved' when all abilities and effects triggered by it entering play
/// resolve, including its attachment effect."*
/// (`data/official-faq/Frequently_Asked_Questions.md`.) So the attachment is
/// part of resolution rather than something that happens to a card already
/// resolved — which is why the frame holds the played card across the effect
/// walk and only then disposes of it.
///
/// TODO(#417): a resumed `OnPlay` effect that returns
/// [`EngineOutcome::Rejected`] on a lapsed precondition rolls back the *whole*
/// play (the `AoO` damage + spent action) via `apply()`'s snapshot, rather than
/// suppressing the primary only, as `resume_action_resolution` does for a
/// defeated actor. `resume_activate_ability` shares the gap. A non-fast
/// `OnPlay` card that can reject (Barricade 01038 is one) does so only when
/// the actor has no location or the target is gone, and no corpus reaction to
/// an attack of opportunity is known to cause either. Give this
/// suppress-on-lapse when a board-changing `AoO` reaction lands.
///
/// An event printing a bold designator on its `OnPlay` ability (Blinding Light
/// 01066's **Evade**) performs that action when played, as an activated
/// ability does (`abilities::push_activation_resolution`): the designated
/// action goes on top of the residual effect, so it resolves first, and the
/// card is disposed of only once both have. The legality check asked
/// `designator::can_perform` before anything was paid.
fn complete_play(cx: &mut Cx, investigator: InvestigatorId, card: CardCode) -> EngineOutcome {
    let (_destination, abilities, _is_fast, _card_type) = match resolve_play_target(cx.cards, &card)
    {
        Ok(v) => v,
        Err(outcome) => return outcome,
    };
    // Combine the OnPlay effects into one Seq and push it for the drive loop,
    // below a PlayFromHand frame that holds the card and disposes of it (event →
    // discard; asset → enter play) once the effect pops.
    let eval_ctx = EvalContext::for_controller(investigator).with_card_origin(card.clone());
    cx.state.continuations.push(PlayFromHandFrame {
        investigator,
        card: Some(card),
    });
    let on_play_effects: Vec<Effect> = abilities
        .iter()
        .filter_map(Ability::as_initiated)
        .filter(|a| a.trigger == Trigger::OnPlay)
        .map(|a| a.effect.clone())
        .collect();
    let on_play = (!on_play_effects.is_empty()).then_some(Effect::Seq(on_play_effects));
    evaluator::push_resolution(cx, play_designator(abilities), on_play.as_ref(), eval_ctx);
    EngineOutcome::Done
}

/// The bold action designator a card's `OnPlay` ability prints, if any:
/// Blinding Light 01066's **Evade**. Playing the card performs that action
/// (`ActionDesignator`'s "It lives on the ability, not on the trigger"), so the
/// play's legality, its action description and its resolution all read it from
/// here. No card prints more than one `OnPlay` ability with a designator; the
/// first is the one read.
pub(in crate::engine::dispatch) fn play_designator(
    abilities: &[Ability],
) -> Option<&ActionDesignator> {
    abilities
        .iter()
        .filter_map(Ability::as_initiated)
        .filter(|a| a.trigger == Trigger::OnPlay)
        .find_map(|a| a.designator.as_ref())
}

/// Complete a non-fast card play after its `AoO` loop. The actor-`Active`
/// re-validation gate has already run in
/// [`resume_action_resolution`](crate::engine::dispatch::resume_action_resolution); delegates to
/// [`complete_play`] to run the `OnPlay` effects + asset enter-play.
///
/// On a mid-play defeat the gate suppresses this before it runs, so the card
/// was *announced* (`PlayCommenced`, action spent) but does not resolve — and the
/// card itself, still riding the `ActionResolution` frame, was removed from the
/// game by elimination's sweep (RR p.10 step 1). Neither an event nor an asset
/// reaches a discard pile or the play area: you don't gain the asset if you die
/// paying for it, and a dead investigator has no discard pile to place an event
/// in.
pub(in crate::engine::dispatch) fn resume_play_card(
    cx: &mut Cx,
    investigator: InvestigatorId,
    card: CardCode,
) -> EngineOutcome {
    complete_play(cx, investigator, card)
}

/// Commence playing the card at `source` among `investigator`'s zones (RR
/// Appendix I, step 3: "The card commences being played"): emit
/// [`Event::PlayCommenced`], remove the card from its zone, and hand it back to the
/// caller, which parks it on the frame driving the play. Between here and
/// step 4 the card is in no zone at all — see
/// [`Continuation::take_limbo_cards`](crate::state::Continuation::take_limbo_cards).
///
/// Asset and event alike: the step-3 wording draws no distinction, and carrying
/// an asset on its frame is what keeps a mid-play hand shuffle (a Fast event
/// played in the attack-of-opportunity window this play provokes) from
/// invalidating the disposal.
///
/// Shared by [`play_card`] and the reaction-window event play
/// (`reaction_windows::play_fast_event`). Both callers pay the resource cost
/// before calling and run the card's effect(s) after. The caller guarantees
/// `investigator` exists and `source` holds a card.
pub(in crate::engine::dispatch) fn commence_play(
    cx: &mut Cx,
    investigator: InvestigatorId,
    source: PlaySource,
) -> CardCode {
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("commence_play: caller guarantees investigator exists");
    let card = match source {
        PlaySource::Hand(index) => inv.hand.remove(usize::from(index)),
        // The pile's top is its last element.
        PlaySource::TopOfDiscardPile { .. } => inv
            .discard
            .pop()
            .expect("commence_play: caller guarantees the discard pile holds a card"),
    };
    cx.events.push(Event::PlayCommenced {
        investigator,
        code: card.clone(),
    });
    card
}

/// Place a played event in its owner's discard pile (RR Appendix I step 4:
/// "placed … in its owner's discard pile if it's an event"), emitting
/// [`Event::CardDiscarded`] with `from: Zone::Hand` — hand is the zone the card
/// left when it commenced being played, and it has been in none since.
///
/// **Unless the owner's cards redirect it** to the bottom of their deck
/// (Wendy's Amulet 01014), through
/// [`board::redirect_event_to_bottom_of_deck`], which emits
/// [`Event::CardPlacedOnBottomOfDeck`] in place of the discard. The redirect is
/// checked here, inside step 4, because the Official FAQ puts it there; the
/// helper's doc quotes it.
///
/// An event played from the discard pile (Wendy's Amulet 01014) is
/// placed by the same redirect: the Amulet that let it be played also sends it
/// to the deck's bottom. Only if the Amulet left play mid-resolution would one
/// reach the discard branch, where the event still says `from: Zone::Hand` —
/// the frame does not carry the zone the play started from. Nothing in the
/// corpus discards an Amulet while an event resolves.
///
/// The only caller is [`dispose_play_from_hand`], reached exactly once per play
/// that resolves, so an event is placed exactly once — "simultaneously with the
/// completion" of its effect.
fn place_played_event(cx: &mut Cx, investigator: InvestigatorId, card: CardCode) {
    if board::redirect_event_to_bottom_of_deck(cx, investigator, &card) {
        return;
    }
    if let Some(inv) = cx.state.investigators.get_mut(&investigator) {
        inv.discard.push(card.clone());
    }
    cx.events.push(Event::CardDiscarded {
        code: card,
        from: Zone::Hand,
        to: DiscardPile::Investigator(investigator),
    });
}
