//! The choice row: a choice among cards outside play, as every account that
//! doesn't answer it sees it, on the chooser's tab and with no controls.
//!
//! [`crate::prompt_layout::layout`] decides who gets the row
//! ([`CardChoice::Row`](crate::prompt_layout::CardChoice::Row)); this module
//! decides what it shows, from the choice's [`CardArea`]. A search keeps
//! its cards hidden: `glossary/Search.md`, *"that player is permitted to look
//! at all of the cards in the searched area without revealing those cards to
//! the other players."* So the row of a search carries no card code, and none
//! reaches the DOM. A discard pile is open information, so the row of a choice
//! from one (Scavenging 01073) shows the offered cards face up.
//!
//! Scrying 01061's looked-at cards are hidden the same way, though looking at
//! is not a search (FAQ 2.13, *"if an investigator "looks at" the top 3 cards
//! of their deck, this is not a search effect"*): a product choice, to play as
//! the table does in person.
//!
//! [`ChoiceRow`] is pure and native-tested.

use card_dsl::card_data::CardCode;
use game_core::engine::InputRequest;
use game_core::state::{GameState, InvestigatorId};
use leptos::prelude::*;
use protocol::card_area::CardArea;

use crate::card;
use crate::card_image::CardBack;
use crate::card_modal::CardAreaExt as _;

/// What the row shows: a caption and the cards under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceRow {
    /// What is happening to the cards, as the row's caption reads it: "being
    /// searched".
    pub caption: String,
    /// The cards, as the row lays them out.
    pub cards: RowCards,
}

/// How the row lays the area's cards out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowCards {
    /// This many cards, each face down, showing that card back.
    FaceDown(usize, CardBack),
    /// One face-down deck, standing for the whole of one and showing that card
    /// back. The caption carries its count.
    Deck(CardBack),
    /// These cards, face up: the cards on offer from an area that is open
    /// information.
    FaceUp(Vec<CardCode>),
}

impl ChoiceRow {
    /// The row for `request`'s choice among `area`'s cards in `game`. The
    /// caption comes from the area's kind, never the prompt's text. Whether
    /// the cards lie face down is [`CardArea::is_hidden`], the classification
    /// the event log hides by, and the request is read only for an area whose
    /// cards are face up.
    #[must_use]
    pub fn of(area: CardArea, request: &InputRequest, game: &GameState) -> Self {
        let caption = match area {
            CardArea::SearchedTopOfDeck { .. } => "being searched".to_owned(),
            CardArea::SearchedDeck(investigator) => {
                format!("being searched: {}", cards(deck_size(game, investigator)))
            }
            CardArea::SearchedEncounterDeckAndDiscard => {
                format!("being searched: {}", cards(game.encounter_deck.len()))
            }
            CardArea::LookedAtTopOfDeck { .. } | CardArea::LookedAtTopOfEncounterDeck { .. } => {
                "being looked at".to_owned()
            }
            CardArea::DiscardPile(_) => "being chosen from".to_owned(),
        };
        let laid_out = if area.is_hidden() {
            face_down(area)
        } else {
            RowCards::FaceUp(area.offered(request, game))
        };
        ChoiceRow {
            caption,
            cards: laid_out,
        }
    }
}

/// `area`'s cards laid face down: the top few each on its own back, or a
/// whole deck or pile as one. The back is the area's deck's: a player back
/// from an investigator's deck, an encounter back from the encounter deck. It
/// is read from the area, never from the hidden cards themselves. A search of
/// the encounter deck and discard pile lays out the deck alone, since the
/// discard pile is open on the board.
fn face_down(area: CardArea) -> RowCards {
    let back = match area.investigator() {
        Some(_) => CardBack::Player,
        None => CardBack::Encounter,
    };
    match area {
        CardArea::SearchedTopOfDeck { count, .. }
        | CardArea::LookedAtTopOfDeck { count, .. }
        | CardArea::LookedAtTopOfEncounterDeck { count } => RowCards::FaceDown(count, back),
        CardArea::SearchedDeck(_)
        | CardArea::SearchedEncounterDeckAndDiscard
        | CardArea::DiscardPile(_) => RowCards::Deck(back),
    }
}

/// How many cards `investigator`'s deck holds in `game`.
fn deck_size(game: &GameState, investigator: InvestigatorId) -> usize {
    game.investigators
        .get(&investigator)
        .map_or(0, |inv| inv.deck.len())
}

/// "1 card", "27 cards".
fn cards(count: usize) -> String {
    match count {
        1 => "1 card".to_owned(),
        n => format!("{n} cards"),
    }
}

/// The choice row: its caption over its cards, with no controls.
///
/// A face-down card is a [`CardBack`], as a hidden hand's is, so it names no
/// card. A face-up card is its [card image](card::whole_card_image), as the
/// card modal's is.
#[component]
pub fn ChoiceRowView(row: ChoiceRow) -> impl IntoView {
    let cards = match row.cards {
        RowCards::FaceDown(count, back) => (0..count)
            .map(|_| back.view())
            .collect::<Vec<_>>()
            .into_any(),
        RowCards::Deck(back) => back.view().into_any(),
        RowCards::FaceUp(codes) => codes
            .into_iter()
            .map(card::whole_card_image)
            .collect::<Vec<_>>()
            .into_any(),
    };
    view! {
        <div class="choice-row">
            <span class="zone-label choice-row-caption">{row.caption}</span>
            <div class="choice-row-cards">{cards}</div>
        </div>
    }
}

#[cfg(test)]
mod tests;
