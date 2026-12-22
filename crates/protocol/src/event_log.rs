//! The **event log**'s batches, and the decision of each batch's header.
//!
//! A batch keeps what caused it, a [`BatchHeader`], rather than a rendered
//! header, so each client decides what to print when it draws the batch: a
//! card only the investigator who looked may see is named only to the account
//! holding them then. The header is decided here, from the state before the
//! answer ([`Answered::of`]), because only the server is sure to hold that
//! state.

use game_core::engine::{EngineOutcome, HarmAmount, OptionTarget};
use game_core::event::Event;
use game_core::state::investigator::InvestigatorId;
use game_core::state::{Continuation, GameState};
use serde::{Deserialize, Serialize};

use crate::card_area::CardArea;
use crate::logged_answer::{LoggedOption, LoggedResponse};

/// One applied answer's worth of events, or Start's, under what caused it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogBatch {
    /// What caused the batch.
    pub header: BatchHeader,
    /// The events emitted, in order.
    pub events: Vec<Event>,
}

impl LogBatch {
    /// The event log's first batch: the `events` Start emitted. Those of the
    /// scenario's setup are in the batch of the answer that ran it.
    #[must_use]
    pub fn start(events: Vec<Event>) -> Self {
        Self {
            header: BatchHeader::Start,
            events,
        }
    }

    /// The batch of `events` an answer `by` gave applied, headed by `what` it
    /// answered. The caller decides `what` ([`Answered::of`]) before the
    /// answer applies, while it still holds the game and the prompt the
    /// answer was given to.
    #[must_use]
    pub fn answer(by: InvestigatorId, what: Answered, events: Vec<Event>) -> Self {
        Self {
            header: BatchHeader::Answer { by, what },
            events,
        }
    }
}

/// What caused a [`LogBatch`]: Start, or an answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchHeader {
    /// Start: seating, trauma and the opening hands.
    Start,
    /// An answer `by` gave to a prompt.
    Answer {
        /// The investigator who answered.
        by: InvestigatorId,
        /// What they answered.
        what: Answered,
    },
}

/// What an answer in the log answered, decided from the prompt it answered
/// ([`Answered::of`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answered {
    /// One option picked, by its label.
    Pick {
        /// The picked option's label.
        label: String,
        /// Whether the option is a card only the investigator answering sees:
        /// one in a searched or looked-at deck ([`CardArea::is_hidden`]), or
        /// one an effect has them choose in their hand.
        hidden: bool,
    },
    /// Several options picked at once, by their labels, under what the pick
    /// did.
    PickMultiple {
        /// What the pick did.
        picking: MultiPick,
        /// Each picked option's label, in order.
        labels: Vec<String>,
        /// Whether the picked cards are seen only by the investigator
        /// answering: a mulligan's, from a hand the others see face down.
        hidden: bool,
    },
    /// A whole deal of damage and horror assigned, in the order answered.
    Assign {
        /// What each card used was assigned.
        shares: Vec<AnsweredShare>,
    },
    /// A pass.
    Pass,
    /// The Mythos draw: the `Confirm` anchored to the encounter deck
    /// (ADR 0011).
    DrawEncounterCard,
    /// Any other `Confirm`.
    Confirm,
}

/// One card's share of a deal an answer assigned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredShare {
    /// The option's label, its card's name.
    pub label: String,
    /// The damage and horror it was assigned.
    pub amount: HarmAmount,
}

/// What a multi-pick answer did, which its wire form doesn't say: a mulligan, a
/// hand-size discard and a commit all arrive as the same
/// [`LoggedResponse::PickMultiple`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiPick {
    /// Cards committed to a skill test.
    Commit,
    /// Cards set aside and redrawn in a setup mulligan. Always hidden: they
    /// came from a hand the other accounts see face down, and go back into
    /// the deck unseen.
    Mulligan,
    /// Cards discarded down to the Upkeep hand size.
    HandSizeDiscard,
    /// A multi-pick on any other top frame. No prompt takes one today, so the
    /// header names the cards without saying what they did rather than guess.
    Unrecognised,
}

impl MultiPick {
    /// What a multi-pick answered on `before` (the game before the answer
    /// applied) does, read off its top frame: a skill test's commit prompt, a
    /// mulligan, or a hand-size discard.
    fn answered_on(before: &GameState) -> Self {
        match before.continuations.top() {
            Some(Continuation::SkillTest(_)) => Self::Commit,
            Some(Continuation::Mulligan(_)) => Self::Mulligan,
            Some(Continuation::HandSizeDiscard(_)) => Self::HandSizeDiscard,
            _ => Self::Unrecognised,
        }
    }
}

/// Whether `option` is a hand card an effect asks for, on `before`'s top frame:
/// the card Amnesia 01096 keeps, which stays in a hand the other accounts see
/// face down. When the effect does show the card, the batch's events name it.
///
/// The other single picks of a hand card open it at once, so they are named: a
/// play from the turn menu, a card discarded to pay a cost, and the waiting
/// weakness to resolve next.
fn effect_picks_from_hand(before: &GameState, option: &LoggedOption) -> bool {
    matches!(option.target, Some(OptionTarget::HandCard { .. }))
        && matches!(before.continuations.top(), Some(Continuation::Effect(_)))
}

impl Answered {
    /// What `response` answered, decided from the game `before` the answer
    /// applied and the outcome `answered` that awaited it.
    ///
    /// A pick is hidden when the prompt chose among the cards of a searched
    /// or looked-at deck, the area the board shows face down to everyone else
    /// ([`CardArea::of`]), or when an effect chose among the cards of a hand
    /// (`effect_picks_from_hand`). A multi-pick is what `before`'s top frame
    /// says it did, and hidden when it is a mulligan. A `Confirm` carries
    /// nothing, so it is told by the prompt it confirmed: the Mythos draw is
    /// the `Confirm` anchored to the encounter deck (ADR 0011).
    #[must_use]
    pub fn of(before: &GameState, answered: &EngineOutcome, response: &LoggedResponse) -> Self {
        let request = match answered {
            EngineOutcome::AwaitingInput { request, .. } => Some(request),
            _ => None,
        };
        match response {
            LoggedResponse::PickSingle { option } => Answered::Pick {
                label: option.label.clone(),
                hidden: request
                    .and_then(CardArea::of)
                    .is_some_and(CardArea::is_hidden)
                    || effect_picks_from_hand(before, option),
            },
            LoggedResponse::PickMultiple { options } => {
                let picking = MultiPick::answered_on(before);
                Answered::PickMultiple {
                    picking,
                    labels: options.iter().map(|o| o.label.clone()).collect(),
                    hidden: picking == MultiPick::Mulligan,
                }
            }
            LoggedResponse::Assign { shares } => Answered::Assign {
                shares: shares
                    .iter()
                    .map(|share| AnsweredShare {
                        label: share.option.label.clone(),
                        amount: share.amount,
                    })
                    .collect(),
            },
            LoggedResponse::Skip => Answered::Pass,
            LoggedResponse::Confirm => {
                if request.is_some_and(|r| r.target == Some(OptionTarget::EncounterDeck)) {
                    Answered::DrawEncounterCard
                } else {
                    Answered::Confirm
                }
            }
        }
    }
}
