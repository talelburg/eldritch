//! The **card area** a card choice is made among, read off the prompt's anchors.
//!
//! The engine anchors each offered card by its position, and the prompt by
//! the area the choice is made among (ADR 0011). [`CardArea::of`] reads those
//! two anchors, never the prompt's text or an option's label.
//! [`CardArea::is_hidden`] says whether the area's cards are seen only by the
//! investigator choosing among them, which decides both what the board shows
//! face down and what the event log names ([`Answered::Pick`]).
//!
//! [`Answered::Pick`]: crate::event_log::Answered::Pick

use game_core::engine::{InputRequest, OptionTarget};
use game_core::state::investigator::InvestigatorId;

/// The cards a card choice is made among, read from the prompt's area anchor.
///
/// The client reads each card's code from its own state, at the area's
/// positions, so the area also says how many cards there are to show face
/// down to an account that doesn't answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardArea {
    /// The top `count` cards of `investigator`'s deck, being searched (Old
    /// Book of Lore 01031, Arcane Initiate 01063). `count` is already cut to
    /// the cards the deck holds.
    SearchedTopOfDeck {
        /// The deck's owner.
        investigator: InvestigatorId,
        /// How many cards from the top.
        count: usize,
    },
    /// `investigator`'s whole deck, being searched (Research Librarian 01032).
    SearchedDeck(InvestigatorId),
    /// The top `count` cards of `investigator`'s deck, being looked at and put
    /// back in any order (Scrying 01061). Not a search (FAQ 2.13). `count` is
    /// already cut to the cards the deck holds, and stays the whole region
    /// looked at on every pick, the cards placed so far included.
    LookedAtTopOfDeck {
        /// The deck's owner.
        investigator: InvestigatorId,
        /// How many cards from the top.
        count: usize,
    },
    /// The top `count` cards of the encounter deck, being looked at and put
    /// back in any order (Scrying 01061), as [`CardArea::LookedAtTopOfDeck`].
    LookedAtTopOfEncounterDeck {
        /// How many cards from the top.
        count: usize,
    },
    /// The whole encounter deck and the encounter discard pile, being searched
    /// together (Mysterious Chanting 01171).
    SearchedEncounterDeckAndDiscard,
    /// `investigator`'s discard pile, chosen from (Scavenging 01073). A
    /// discard pile is open information, so its cards are face up to all.
    DiscardPile(InvestigatorId),
}

/// Where in a [`CardArea`] a card is: which pile, and how far into it.
///
/// The pile is part of it because an area can span two
/// ([`CardArea::SearchedEncounterDeckAndDiscard`]), each counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPosition {
    /// In the area's deck, 0 being the top card.
    InDeck(usize),
    /// In the area's discard pile, 0 being the bottom card.
    InDiscard(usize),
}

impl CardArea {
    /// The area `request` makes its choice among, when it is a card choice:
    /// the request's anchor names an area, and every option is anchored to a card
    /// in it. `None` for any other prompt.
    #[must_use]
    pub fn of(request: &InputRequest) -> Option<Self> {
        let area = match request.target.as_ref()? {
            OptionTarget::SearchedTopOfDeck {
                investigator,
                count,
            } => CardArea::SearchedTopOfDeck {
                investigator: *investigator,
                count: usize::from(*count),
            },
            OptionTarget::PlayerDeck(investigator) => CardArea::SearchedDeck(*investigator),
            OptionTarget::LookedAtTopOfDeck {
                investigator,
                count,
            } => CardArea::LookedAtTopOfDeck {
                investigator: *investigator,
                count: usize::from(*count),
            },
            OptionTarget::LookedAtTopOfEncounterDeck { count } => {
                CardArea::LookedAtTopOfEncounterDeck {
                    count: usize::from(*count),
                }
            }
            OptionTarget::SearchedEncounterDeckAndDiscard => {
                CardArea::SearchedEncounterDeckAndDiscard
            }
            OptionTarget::DiscardPile(investigator) => CardArea::DiscardPile(*investigator),
            _ => return None,
        };
        let every_option_in_it = !request.options.is_empty()
            && request.options.iter().all(|option| {
                option
                    .target
                    .as_ref()
                    .and_then(|t| area.position_of(t))
                    .is_some()
            });
        every_option_in_it.then_some(area)
    }

    /// Whose deck or pile it is: `None` for the encounter deck's.
    #[must_use]
    pub fn investigator(self) -> Option<InvestigatorId> {
        match self {
            CardArea::SearchedTopOfDeck { investigator, .. }
            | CardArea::SearchedDeck(investigator)
            | CardArea::LookedAtTopOfDeck { investigator, .. }
            | CardArea::DiscardPile(investigator) => Some(investigator),
            CardArea::LookedAtTopOfEncounterDeck { .. }
            | CardArea::SearchedEncounterDeckAndDiscard => None,
        }
    }

    /// Whether the area's cards are seen only by the investigator choosing
    /// among them: a searched or looked-at deck. Everyone else sees them face
    /// down on the board, and unnamed in the event log. A discard pile is
    /// open information (`glossary/Discard_Piles.md`: *"Each discard pile is
    /// open information"*), but one searched together with a deck is hidden with
    /// it, since a pick may come from either.
    #[must_use]
    pub fn is_hidden(self) -> bool {
        match self {
            CardArea::SearchedTopOfDeck { .. }
            | CardArea::SearchedDeck(_)
            | CardArea::LookedAtTopOfDeck { .. }
            | CardArea::LookedAtTopOfEncounterDeck { .. }
            | CardArea::SearchedEncounterDeckAndDiscard => true,
            CardArea::DiscardPile(_) => false,
        }
    }

    /// The position in this area of the card `anchor` names, or `None` when it
    /// names no card here.
    #[must_use]
    pub fn position_of(self, anchor: &OptionTarget) -> Option<CardPosition> {
        let in_deck = || match anchor {
            OptionTarget::DeckCard {
                investigator,
                index,
            } if self.investigator() == Some(*investigator) => Some(index.to_usize()),
            OptionTarget::EncounterDeckCard { index } if self.investigator().is_none() => {
                Some(index.to_usize())
            }
            _ => None,
        };
        let in_discard = || match anchor {
            OptionTarget::DiscardCard {
                investigator,
                index,
            } if self.investigator() == Some(*investigator) => Some(index.to_usize()),
            OptionTarget::EncounterDiscardCard { index } if self.investigator().is_none() => {
                Some(index.to_usize())
            }
            _ => None,
        };
        match self {
            CardArea::SearchedTopOfDeck { count, .. }
            | CardArea::LookedAtTopOfDeck { count, .. }
            | CardArea::LookedAtTopOfEncounterDeck { count } => in_deck()
                .filter(|index| *index < count)
                .map(CardPosition::InDeck),
            CardArea::SearchedDeck(_) => in_deck().map(CardPosition::InDeck),
            CardArea::SearchedEncounterDeckAndDiscard => in_deck()
                .map(CardPosition::InDeck)
                .or_else(|| in_discard().map(CardPosition::InDiscard)),
            CardArea::DiscardPile(_) => in_discard().map(CardPosition::InDiscard),
        }
    }
}
