//! The card modal: a choice among cards **outside play** renders as the cards
//! themselves, each with a verb button, instead of as name buttons on the
//! prompt strip.
//!
//! The engine anchors each offered card by its position, and the prompt by
//! the area the choice is made among (ADR 0011), one of the [`CardArea`]s: the
//! searched top N of a deck, a whole deck being searched, the encounter deck and
//! discard pile being searched together, the top N of a deck or of the encounter
//! deck being looked at, or a discard pile. This module reads the cards at the
//! area [`CardArea::of`] names from the client's own state. It never parses the
//! prompt's text or an option's label.
//!
//! The modal is the **sole** surface for the choice, as the decision modal is
//! for a decision: while it is up, the prompt strip renders neither the prompt
//! text nor these options.
//!
//! The verb on each offered card's button comes from the area: Draw for a
//! search, Take for a discard pile, and Place next for looked-at cards, whose
//! cards already placed are shown apart in a row labelled "top". A search of two
//! piles shows each pile's offered cards in a row labelled with the pile.
//!
//! [`live_card_modal`] and [`CardAreaExt`] are pure and native-tested.

use card_dsl::card_data::CardCode;
use game_core::action::InputResponse;
use game_core::engine::{InputRequest, OptionId};
use game_core::state::{GameState, InvestigatorId};
use leptos::prelude::*;
use protocol::card_area::{CardArea, CardPosition};

use crate::card;
use crate::controls;
use crate::drag::Drag;
use crate::store::{self, ClientState};

/// What clicking an offered card does, as its button names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// Draw the searched card: into hand, or from the encounter deck or
    /// discard pile to resolve.
    Draw,
    /// Put the looked-at card next on top of the deck, under those placed
    /// already.
    PlaceNext,
    /// Take the chosen card from the discard pile into hand.
    Take,
}

impl Verb {
    /// The button's text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Verb::Draw => "Draw",
            Verb::PlaceNext => "Place next",
            Verb::Take => "Take",
        }
    }
}

/// What the card modal and the choice row make of a [`CardArea`].
///
/// The verb on an offered card's button, the cards offered, and where the
/// cards not offered go. The classification itself, which the event log reads
/// too, is [`CardArea`]'s own.
pub trait CardAreaExt {
    /// What an offered card's button does.
    fn verb(self) -> Verb;

    /// The cards `request` offers from this area in `game`, top first: what
    /// the modal shows with a verb.
    fn offered(self, request: &InputRequest, game: &GameState) -> Vec<CardCode>;

    /// Whether the cards not offered fold away under a count. A whole deck or
    /// pile is too many to lay out; the top few are shown alongside the
    /// offered ones, so a player sees what they passed over.
    fn collapses_others(self) -> bool;

    /// Whether the cards not offered are the ones placed so far. Scrying offers
    /// only the cards still to place, and the engine has already moved each
    /// one placed to the top, so the area's top positions that aren't offered
    /// are the order built so far.
    fn places_others(self) -> bool;
}

impl CardAreaExt for CardArea {
    fn verb(self) -> Verb {
        match self {
            CardArea::SearchedTopOfDeck { .. }
            | CardArea::SearchedDeck(_)
            | CardArea::SearchedEncounterDeckAndDiscard => Verb::Draw,
            CardArea::LookedAtTopOfDeck { .. } | CardArea::LookedAtTopOfEncounterDeck { .. } => {
                Verb::PlaceNext
            }
            CardArea::DiscardPile(_) => Verb::Take,
        }
    }

    fn offered(self, request: &InputRequest, game: &GameState) -> Vec<CardCode> {
        slots(self, game)
            .into_iter()
            .filter(|(position, _)| option_at(request, self, *position).is_some())
            .map(|(_, code)| code)
            .collect()
    }

    fn collapses_others(self) -> bool {
        matches!(
            self,
            CardArea::SearchedDeck(_)
                | CardArea::SearchedEncounterDeckAndDiscard
                | CardArea::DiscardPile(_)
        )
    }

    fn places_others(self) -> bool {
        matches!(
            self,
            CardArea::LookedAtTopOfDeck { .. } | CardArea::LookedAtTopOfEncounterDeck { .. }
        )
    }
}

/// `area`'s cards in `game`, top first, each with its position as an
/// anchor names it. The encounter deck's come before its discard pile's.
fn slots(area: CardArea, game: &GameState) -> Vec<(CardPosition, CardCode)> {
    let player = |investigator: InvestigatorId| game.investigators.get(&investigator);
    match area {
        CardArea::SearchedTopOfDeck {
            investigator,
            count,
        }
        | CardArea::LookedAtTopOfDeck {
            investigator,
            count,
        } => player(investigator).map_or_else(Vec::new, |inv| {
            from_the_top(&inv.deck).take(count).collect()
        }),
        CardArea::SearchedDeck(investigator) => {
            player(investigator).map_or_else(Vec::new, |inv| from_the_top(&inv.deck).collect())
        }
        CardArea::LookedAtTopOfEncounterDeck { count } => {
            from_the_top(&game.encounter_deck).take(count).collect()
        }
        CardArea::SearchedEncounterDeckAndDiscard => from_the_top(&game.encounter_deck)
            .chain(discarded_last_first(&game.encounter_discard))
            .collect(),
        CardArea::DiscardPile(investigator) => player(investigator)
            .map_or_else(Vec::new, |inv| discarded_last_first(&inv.discard).collect()),
    }
}

/// A deck's cards, top first, each with its position.
fn from_the_top<'a>(
    deck: impl IntoIterator<Item = &'a CardCode> + 'a,
) -> impl Iterator<Item = (CardPosition, CardCode)> + 'a {
    deck.into_iter()
        .enumerate()
        .map(|(index, code)| (CardPosition::InDeck(index), code.clone()))
}

/// A discard pile's cards, top first, each with its position.
fn discarded_last_first(pile: &[CardCode]) -> impl Iterator<Item = (CardPosition, CardCode)> + '_ {
    pile.iter()
        .enumerate()
        .rev()
        .map(|(index, code)| (CardPosition::InDiscard(index), code.clone()))
}

/// The label of the row a card at `position` in `area` is shown in: its pile's
/// name when the area spans two, `None` when it is one pile.
fn row_label(area: CardArea, position: CardPosition) -> Option<&'static str> {
    match (area, position) {
        (CardArea::SearchedEncounterDeckAndDiscard, CardPosition::InDeck(_)) => {
            Some("Encounter deck")
        }
        (CardArea::SearchedEncounterDeckAndDiscard, CardPosition::InDiscard(_)) => {
            Some("Discard pile")
        }
        _ => None,
    }
}

/// One card the modal shows face up, with the option that takes it when it is
/// offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalCard {
    /// The card, read from the client's state at its position.
    pub code: CardCode,
    /// The option a click on its verb button submits; `None` for a card in
    /// the area that isn't offered.
    pub option: Option<OptionId>,
}

/// One row of the cards laid out in the modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalRow {
    /// The pile its cards are in, when the area spans two; `None` otherwise.
    pub label: Option<&'static str>,
    /// Its cards, top first.
    pub cards: Vec<ModalCard>,
}

/// The live card choice, as the answering account's modal shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardModal {
    /// The engine's prompt.
    pub prompt: String,
    /// The area the choice is made among.
    pub area: CardArea,
    /// The cards laid out in the modal, in the area's order: every offered
    /// card, and for an area that neither collapses nor places, the cards
    /// passed over too. One row, or one for each pile of an area spanning two;
    /// a pile with no card to lay out has none.
    pub shown: Vec<ModalRow>,
    /// The cards placed so far, top first, shown apart in a row labelled
    /// "top". Empty but for an area that places its cards (Scrying).
    pub placed: Vec<CardCode>,
    /// The area's cards not offered, folded under a count. Empty for an area
    /// that doesn't collapse, whose other cards are in `shown`.
    pub collapsed: Vec<CardCode>,
}

impl CardModal {
    /// What an offered card's button does.
    #[must_use]
    pub fn verb(&self) -> Verb {
        self.area.verb()
    }

    /// The heading over the collapsed cards, `None` when nothing is collapsed.
    #[must_use]
    pub fn collapsed_label(&self) -> Option<String> {
        let others = match self.collapsed.len() {
            0 => return None,
            1 => "1 other card".to_owned(),
            n => format!("{n} other cards"),
        };
        Some(match self.area {
            // A discard pile is chosen from, not searched. Looked-at cards
            // never collapse (they are placed), and are not searched either.
            CardArea::DiscardPile(_)
            | CardArea::LookedAtTopOfDeck { .. }
            | CardArea::LookedAtTopOfEncounterDeck { .. } => others,
            CardArea::SearchedTopOfDeck { .. }
            | CardArea::SearchedDeck(_)
            | CardArea::SearchedEncounterDeckAndDiscard => format!("{others} searched"),
        })
    }
}

/// The option of `request` that takes the card at `position` in `area`, if
/// one does.
fn option_at(request: &InputRequest, area: CardArea, position: CardPosition) -> Option<OptionId> {
    request
        .options
        .iter()
        .find(|option| option.target.as_ref().and_then(|t| area.position_of(t)) == Some(position))
        .map(|option| option.id)
}

/// The live prompt and its area, when it is a card choice this account
/// answers.
fn live_request(state: &ClientState) -> Option<(InputRequest, CardArea)> {
    let request = state.answerable_request()?;
    let area = CardArea::of(&request)?;
    Some((request, area))
}

/// The live card choice this account answers, or `None` when the live prompt
/// is not one (or there is none). Pure.
#[must_use]
pub fn live_card_modal(state: &ClientState) -> Option<CardModal> {
    let (request, area) = live_request(state)?;
    let game = state.game.as_ref()?;
    let mut shown: Vec<ModalRow> = Vec::new();
    let mut placed = Vec::new();
    let mut collapsed = Vec::new();
    for (position, code) in slots(area, game) {
        match option_at(&request, area, position) {
            None if area.collapses_others() => collapsed.push(code),
            None if area.places_others() => placed.push(code),
            option => {
                let label = row_label(area, position);
                let card = ModalCard { code, option };
                match shown.last_mut() {
                    Some(row) if row.label == label => row.cards.push(card),
                    _ => shown.push(ModalRow {
                        label,
                        cards: vec![card],
                    }),
                }
            }
        }
    }
    Some(CardModal {
        prompt: request.prompt,
        area,
        shown,
        placed,
        collapsed,
    })
}

/// True iff the card modal is up.
///
/// Public because the prompt strips consult it: the modal is the sole surface
/// for its choice, so the rule lives here, with the view it governs, as
/// [`crate::decision::modal_is_live`] does for a decision. Pure.
#[must_use]
pub fn modal_is_live(state: &ClientState) -> bool {
    live_request(state).is_some()
}

/// The card modal. Renders nothing unless a card choice this account answers
/// is live.
///
/// A scrim over the board and a panel carrying the engine's prompt and the
/// cards, each its [card image](card::whole_card_image), so its full text
/// shows (or, should the image fail, the whole [`Card`](card::Card)).
/// An offered card has its verb button under it. **Dismissible only by
/// choosing a card**: every exit submits engine input, so neither a backdrop
/// click nor Escape is wired, the rule the decision modal follows.
///
/// **Draggable** ([`crate::drag`]), so a player can move it aside and read the
/// board before choosing. A press that lands on a verb button starts no drag.
#[component]
pub fn CardModalView() -> impl IntoView {
    let store = store::use_store();
    // The prompt's fingerprint: the log position of the prompt a live modal is
    // up for, as the decision modal's is.
    let drag = Drag::per_prompt(move || store.with(|s| modal_is_live(s).then_some(s.prompt)));
    let modal = Memo::new(move |_| store.with(live_card_modal));
    view! {
        {move || {
            let Some(modal) = modal.get() else {
                return ().into_any();
            };
            let verb = modal.verb().label();
            let collapsed_label = modal.collapsed_label();
            // Scrying's order built so far, top first, apart from the cards
            // still to place and with no verb.
            let placed = (!modal.placed.is_empty()).then(|| {
                let cards: Vec<_> = modal
                    .placed
                    .into_iter()
                    .map(card::whole_card_image)
                    .collect();
                view! {
                    <div class="card-modal-placed">
                        <span class="card-modal-placed-label">"top"</span>
                        <div class="card-modal-row">{cards}</div>
                    </div>
                }
            });
            let shown: Vec<_> = modal
                .shown
                .into_iter()
                .map(|ModalRow { label, cards }| {
                    let label = label
                        .map(|label| view! { <p class="card-modal-row-label">{label}</p> });
                    let cards: Vec<_> = cards
                        .into_iter()
                        .map(|card| modal_card_view(card, verb))
                        .collect();
                    view! {
                        {label}
                        <div class="card-modal-row">{cards}</div>
                    }
                })
                .collect();
            let collapsed = collapsed_label.map(|label| {
                let cards: Vec<_> = modal
                    .collapsed
                    .into_iter()
                    .map(card::whole_card_image)
                    .collect();
                view! {
                    <details class="card-modal-others">
                        <summary>{label}</summary>
                        <div class="card-modal-row">{cards}</div>
                    </details>
                }
            });
            view! {
                // No `on:click` on the backdrop: every exit is engine input.
                <div class="card-modal-backdrop" style=move || drag.scrim_style()></div>
                <section
                    class="card-modal"
                    style=move || drag.transform_style()
                    on:pointerdown=move |ev| drag.down(&ev)
                    on:pointermove=move |ev| drag.movement(&ev)
                    on:pointerup=move |ev| drag.up(&ev)
                >
                    <p class="card-modal-prompt">{modal.prompt}</p>
                    {placed}
                    {shown}
                    {collapsed}
                </section>
            }
            .into_any()
        }}
    }
}

/// A card laid out in the modal, with its `verb` button under it when it is
/// offered.
fn modal_card_view(ModalCard { code, option }: ModalCard, verb: &'static str) -> impl IntoView {
    let button = option.map(|id| {
        view! {
            <button
                class="card-modal-verb"
                on:click=move |_| controls::submit(InputResponse::PickSingle(id))
            >
                {verb}
            </button>
        }
    });
    view! {
        <div class="card-modal-card">
            {card::whole_card_image(code)}
            {button}
        </div>
    }
}

#[cfg(test)]
mod tests;
