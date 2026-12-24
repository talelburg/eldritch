//! The weaknesses that entered an investigator's hand together during play,
//! waiting there to be revealed and resolved one at a time.
//!
//! [`queue_entering_weaknesses`] queues them on a [`WaitingWeaknessesFrame`],
//! and the frame resolves them in the order their drawer picks.
//! `data/official-faq/Frequently_Asked_Questions.md`:
//!
//! > Anytime you draw one or more cards, the card draw occurs simultaneously
//! > unless the effect uses the phrase "one at a time." Then, once all of the
//! > cards have been drawn, you must resolve all Revelation abilities on those
//! > cards (in an order of your choosing).
//!
//! **A waiting weakness is a card in hand** until its turn comes:
//! `glossary/Drawing_Cards.md` has drawn cards *"added to his or her hand"*, and
//! `glossary/Limbo.md` has a treachery enter limbo only *"while its revelation
//! ability is being resolved"*. So Amnesia 01096, resolving first, finds the
//! others in hand. No source rules on that case; it is an interpretation of
//! those two clauses.
//!
//! **One discarded while it waits still resolves**, from the discard pile. The
//! FAQ sentence above says *"must"*, and so does its answer on Forced Learning:
//! *"If you draw 2 weaknesses, you cannot discard either one, and must resolve
//! both of them."* One removed from the game doesn't:
//! `glossary/Removed_from_Game.md`, it *"has no further interaction with the
//! game in any manner for the duration of its removal."*
//!
//! **Every weakness that resolves on being drawn is offered**, an enemy with no
//! Revelation (Mob Enforcer 01101) included. The FAQ sentence names only
//! Revelation abilities and gives such an enemy no place in the order, so
//! leaving it out would mean inventing one.

use card_dsl::card_data::{CardCode, CardType};
use card_dsl::dsl::{Ability, Trigger};

use crate::action::InputResponse;
use crate::card_registry::CardRegistry;
use crate::engine::dispatch::step::{step_owned, Step};
use crate::engine::dispatch::{choice, encounter};
use crate::engine::outcome::{ChoiceOption, EngineOutcome, InputRequest, OptionId, OptionTarget};
use crate::engine::Cx;
use crate::event::Event;
use crate::state::{GameState, Investigator, InvestigatorId, Owner, WaitingWeaknessesFrame};

/// How a weakness entering its bearer's hand resolves. `glossary/Weakness.md`
/// gives the rule for each cardtype:
///
/// > When an investigator draws a weakness with an encounter cardtype *(for
/// > example, an enemy or a treachery weakness)*, resolve that card as if it
/// > were just drawn from the encounter deck.
///
/// > When an investigator draws a weakness with a player cardtype *(for
/// > example, an asset, an event, or a skill weakness)*, resolve any Revelation
/// > effects on the card, and add it to that investigator's hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeaknessResolution {
    /// A treachery or enemy weakness: it leaves the hand and resolves through
    /// the encounter-card path ([`encounter::resolve_encounter_card`]), owned by
    /// its bearer — the same frame, pause, `EncounterCardDrawn` timing point,
    /// disposal and surge as an encounter-deck draw. A one-shot treachery ends in
    /// the bearer's discard pile, a persistent one in their threat area, and an
    /// enemy spawns.
    EncounterCard,
    /// An asset weakness with a Revelation (The Necronomicon 01009): its
    /// Revelation is pushed on its own, with no frame and no timing point.
    ///
    /// **Only the into-play shape is handled.** The card is removed from hand
    /// on the assumption that its Revelation puts it into play, which is the
    /// only shape in the corpus (The Necronomicon is the only asset weakness).
    /// An asset weakness whose Revelation leaves it in hand would need to stay
    /// there.
    Revelation,
}

/// Whether the weakness `code`, entering its bearer's hand, resolves, and how
/// ([`WeaknessResolution`]), with the card type its reveal announces. `None`
/// for a card that is not a weakness, for an event or skill weakness (Dark
/// Memory 01013 stays in hand to be played), for an asset weakness without a
/// Revelation, and for codes the registry doesn't know.
fn weakness_resolution(
    cards: &CardRegistry,
    code: &CardCode,
) -> Option<(WeaknessResolution, CardType)> {
    let meta = cards.metadata_for(code)?;
    if !meta.is_weakness() {
        return None;
    }
    let card_type = meta.card_type();
    let resolution = match card_type {
        CardType::Treachery | CardType::Enemy => WeaknessResolution::EncounterCard,
        CardType::Asset
            if cards
                .abilities_for(code)
                .unwrap_or_default()
                .iter()
                .filter_map(Ability::as_initiated)
                .any(|a| a.trigger == Trigger::Revelation) =>
        {
            WeaknessResolution::Revelation
        }
        _ => return None,
    };
    Some((resolution, card_type))
}

/// Queue the weaknesses among the cards that have just entered
/// `investigator`'s hand, which are those from index `first_entered` on: each
/// one [`weakness_resolution`] says resolves waits on a
/// [`WaitingWeaknessesFrame`]. Nothing is pushed when there are none.
///
/// Only the cards that just entered are scanned. A weakness already in hand has
/// had its chance, and one a later draw found there would otherwise resolve
/// twice.
///
/// Called for a draw once the whole draw has landed in hand, and for the one
/// card a search takes, which wasn't drawn. `glossary/Weakness.md`: *"If a
/// weakness enters an investigator's hand in a manner that did not involve
/// drawing the card, that investigator must resolve the card (including any
/// Revelation abilities) as if he or she had just drawn it."* The Necronomicon's
/// ruling (<https://arkhamdb.com/card/01009>) names the case: *"If you add this
/// to your hand without drawing (e.g. via Research Librarian), the
/// **Revelation** ability still triggers."*
///
/// **This only queues** (ADR 0003): a caller puts on the stack above it only
/// what resolves before the weaknesses do.
///
/// MUST NOT be called from the setup opening-hand / mulligan path — those *set
/// aside* weaknesses, they do not resolve them.
pub(in crate::engine) fn queue_entering_weaknesses(
    cx: &mut Cx,
    investigator: InvestigatorId,
    first_entered: usize,
) {
    let Some(inv) = cx.state.investigators.get(&investigator) else {
        return;
    };
    let waiting: Vec<CardCode> = inv
        .hand
        .iter()
        .skip(first_entered)
        .filter(|code| weakness_resolution(cx.cards, code).is_some())
        .cloned()
        .collect();
    if !waiting.is_empty() {
        cx.state.continuations.push(WaitingWeaknessesFrame {
            investigator,
            waiting,
        });
    }
}

/// Where a waiting weakness is, by its index there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitingPlace {
    Hand(usize),
    Discard(usize),
}

/// Where each of `waiting` is, in order: in `inv`'s hand, or in their discard
/// pile if it isn't in hand, or `None` if it is in neither. Two copies of one
/// card are never both found at one place.
fn locate(inv: &Investigator, waiting: &[CardCode]) -> Vec<Option<WaitingPlace>> {
    let mut found: Vec<Option<WaitingPlace>> = Vec::with_capacity(waiting.len());
    for code in waiting {
        let in_hand = (0..inv.hand.len()).map(|i| (&inv.hand[i], WaitingPlace::Hand(i)));
        // The pile's top is its last card, and the copy discarded while it
        // waited is above any older one.
        let in_discard = (0..inv.discard.len())
            .rev()
            .map(|i| (&inv.discard[i], WaitingPlace::Discard(i)));
        let place = in_hand
            .chain(in_discard)
            .find(|(card, place)| *card == code && !found.contains(&Some(*place)))
            .map(|(_, place)| place);
        found.push(place);
    }
    found
}

/// The weaknesses `frame` offers, each by its index in `waiting` with where it
/// is, in that order.
///
/// Copies of one card in the discard pile are offered once. They have no board
/// anchor to tell them apart, and a stored game finds the option picked by its
/// label (ADR 0022).
fn offers(state: &GameState, frame: &WaitingWeaknessesFrame) -> Vec<(usize, WaitingPlace)> {
    let Some(inv) = state.investigators.get(&frame.investigator) else {
        return Vec::new();
    };
    let mut discarded: Vec<&CardCode> = Vec::new();
    locate(inv, &frame.waiting)
        .into_iter()
        .enumerate()
        .filter_map(|(i, place)| place.map(|place| (i, place)))
        .filter(|&(i, place)| match place {
            WaitingPlace::Hand(_) => true,
            WaitingPlace::Discard(_) => {
                let code = &frame.waiting[i];
                let new = !discarded.contains(&code);
                discarded.push(code);
                new
            }
        })
        .collect()
}

/// The `drive` loop's step for a [`WaitingWeaknessesFrame`] on top: drop what
/// is no longer waiting, then ask the drawer which weakness resolves next, or
/// start the only one there is to pick unasked. With none left the frame is
/// spent.
///
/// Reached first once the draw is complete, its empty-deck horror included, and
/// again after each weakness has resolved in full. A drawer defeated meanwhile
/// has no hand or discard pile left, so nothing is waiting.
pub(in crate::engine::dispatch) fn drive(cx: &mut Cx) -> EngineOutcome {
    step_owned(cx, drive_owned)
}

/// [`drive`] on the frame it was handed (ADR 0025).
fn drive_owned(cx: &mut Cx, mut frame: WaitingWeaknessesFrame) -> Step<WaitingWeaknessesFrame> {
    if let Some(inv) = cx.state.investigators.get(&frame.investigator) {
        let mut places = locate(inv, &frame.waiting).into_iter();
        frame
            .waiting
            .retain(|_| places.next().is_some_and(|place| place.is_some()));
    }
    match offers(cx.state, &frame)[..] {
        [] => Step::Done(EngineOutcome::Done),
        [(index, place)] => start(cx, frame, index, place),
        _ => Step::Suspend(frame),
    }
}

/// What a [`WaitingWeaknessesFrame`] asks: which waiting weakness resolves
/// next. The text names no card, because the other players read it on the
/// drawer's strip while the weaknesses are hidden in hand. One of the
/// [prompt table](crate::engine::dispatch::prompt::request)'s helpers.
///
/// A weakness in hand is anchored to its hand card. One in the discard pile is
/// un-anchored, so it lands on the drawer's prompt strip: a client shows an
/// option anchored to a card in the pile only when the whole prompt is about
/// the pile (ADR 0011).
pub(in crate::engine::dispatch) fn request(
    state: &GameState,
    cards: &CardRegistry,
    frame: &WaitingWeaknessesFrame,
) -> InputRequest {
    let options = (0..)
        .zip(offers(state, frame))
        .map(|(id, (index, place))| {
            let label = choice::card_name(cards, &frame.waiting[index]);
            ChoiceOption::new(OptionId(id), label).maybe_at(match place {
                WaitingPlace::Hand(hand_index) => Some(OptionTarget::HandCard {
                    investigator: frame.investigator,
                    hand_index: u8::try_from(hand_index).expect("request: a hand fits in u8"),
                }),
                WaitingPlace::Discard(_) => None,
            })
        })
        .collect();
    InputRequest::pick_single("Choose which weakness to resolve next.", options)
}

/// Resume a [`WaitingWeaknessesFrame`] with the drawer's pick, a
/// `PickSingle(OptionId)` naming one of the weaknesses offered, and start it. A
/// pick out of range, or a response of another kind, rejects with nothing
/// changed.
pub(in crate::engine::dispatch) fn resume(cx: &mut Cx, response: &InputResponse) -> EngineOutcome {
    step_owned(cx, |cx, frame| resume_owned(cx, frame, response))
}

/// [`resume`] on the frame it was handed (ADR 0025).
fn resume_owned(
    cx: &mut Cx,
    frame: WaitingWeaknessesFrame,
    response: &InputResponse,
) -> Step<WaitingWeaknessesFrame> {
    let InputResponse::PickSingle(OptionId(picked)) = response else {
        let reason =
            format!("ResolveInput: the order of weaknesses expects PickSingle, got {response:?}");
        return Step::Reject(frame, reason.into());
    };
    let offers = offers(cx.state, &frame);
    let Some(&(index, place)) = offers.get(*picked as usize) else {
        let reason = format!(
            "ResolveInput: weakness option {picked} out of range (0..{})",
            offers.len()
        );
        return Step::Reject(frame, reason.into());
    };
    start(cx, frame, index, place)
}

/// Start the waiting weakness at `index`, which is at `place`: take it from
/// there, reveal it, and push its resolution. The frame stays beneath, to be
/// reached again once that has resolved, unless nothing else waits.
///
/// Taking the card first is what the resolution needs: an encounter-cardtype
/// weakness is in limbo while it resolves, and an asset's Revelation puts a
/// fresh instance into play by code, so a copy left in hand would duplicate
/// the card.
fn start(
    cx: &mut Cx,
    mut frame: WaitingWeaknessesFrame,
    index: usize,
    place: WaitingPlace,
) -> Step<WaitingWeaknessesFrame> {
    let investigator = frame.investigator;
    let code = frame.waiting.remove(index);
    let inv = cx
        .state
        .investigators
        .get_mut(&investigator)
        .expect("start: a waiting weakness was found at its drawer");
    match place {
        WaitingPlace::Hand(i) => inv.hand.remove(i),
        WaitingPlace::Discard(i) => inv.discard.remove(i),
    };
    let (resolution, card_type) = weakness_resolution(cx.cards, &code)
        .expect("start: only a weakness that resolves was queued");
    // A weakness from `investigator`'s deck is theirs: they are its bearer
    // (`glossary/Weakness.md`).
    let bearer = Owner::Investigator(investigator);
    match resolution {
        WeaknessResolution::EncounterCard => {
            let metadata = cx
                .cards
                .metadata_for(&code)
                .expect("start: a queued weakness has metadata");
            let outcome =
                encounter::resolve_encounter_card(cx, investigator, code, metadata, bearer);
            if outcome != EngineOutcome::Done {
                return Step::Done(outcome);
            }
        }
        WeaknessResolution::Revelation => {
            cx.events.push(Event::CardRevealed {
                investigator,
                code: code.clone(),
                card_type,
            });
            encounter::push_revelation(cx, investigator, &code, bearer);
        }
    }
    if frame.waiting.is_empty() {
        Step::Done(EngineOutcome::Done)
    } else {
        Step::Keep(frame)
    }
}
