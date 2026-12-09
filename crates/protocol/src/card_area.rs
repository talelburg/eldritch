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
    /// `investigator`'s discard pile, chosen from (Scavenging 01073). A
    /// discard pile is open information, so its cards are face up to all.
    DiscardPile(InvestigatorId),
}

impl CardArea {
    /// The area `request` makes its choice among, when it is a card choice:
    /// the request's anchor names one of the five areas, and every option is
    /// anchored to a card in it. `None` for any other prompt.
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

    /// Whose deck it is: `None` for the encounter deck.
    #[must_use]
    pub fn investigator(self) -> Option<InvestigatorId> {
        match self {
            CardArea::SearchedTopOfDeck { investigator, .. }
            | CardArea::SearchedDeck(investigator)
            | CardArea::LookedAtTopOfDeck { investigator, .. }
            | CardArea::DiscardPile(investigator) => Some(investigator),
            CardArea::LookedAtTopOfEncounterDeck { .. } => None,
        }
    }

    /// Whether the area's cards are seen only by the investigator choosing
    /// among them: a searched or looked-at deck. Everyone else sees them face
    /// down on the board, and unnamed in the event log. A discard pile is
    /// open information (`glossary/Discard_Piles.md`: *"Each discard pile is
    /// open information"*).
    #[must_use]
    pub fn is_hidden(self) -> bool {
        match self {
            CardArea::SearchedTopOfDeck { .. }
            | CardArea::SearchedDeck(_)
            | CardArea::LookedAtTopOfDeck { .. }
            | CardArea::LookedAtTopOfEncounterDeck { .. } => true,
            CardArea::DiscardPile(_) => false,
        }
    }

    /// The position in this area of the card `anchor` names, or `None` when it
    /// names no card here: from the top of a deck, from the bottom of a
    /// discard pile.
    #[must_use]
    pub fn position_of(self, anchor: &OptionTarget) -> Option<usize> {
        if let (
            CardArea::DiscardPile(pile),
            OptionTarget::DiscardCard {
                investigator,
                index,
            },
        ) = (self, anchor)
        {
            return (investigator == &pile).then_some(index.to_usize());
        }
        let (deck, index) = match anchor {
            OptionTarget::DeckCard {
                investigator,
                index,
            } => (Some(*investigator), index.to_usize()),
            OptionTarget::EncounterDeckCard { index } => (None, index.to_usize()),
            _ => return None,
        };
        let within = match self {
            CardArea::SearchedTopOfDeck { count, .. }
            | CardArea::LookedAtTopOfDeck { count, .. }
            | CardArea::LookedAtTopOfEncounterDeck { count } => index < count,
            CardArea::SearchedDeck(_) => true,
            CardArea::DiscardPile(_) => false,
        };
        (deck == self.investigator() && within).then_some(index)
    }
}
