//! Find a piece of the game in a test: [`BoardLookup`] for what is on the
//! board, [`play_in_progress`] for the card mid-play, which is in no zone.

use card_dsl::card_data::CardCode;

use crate::engine::OptionTarget;
use crate::state::{
    ActionResolutionFrame, ActionResume, CardInPlay, CardInstanceId, Continuation, DeckIndex,
    Enemy, EnemyId, GameState, InvestigatorId, Location, LocationId, PlayFromHandFrame,
    SlotDiscardFrame,
};

/// The **innermost** card mid-play, with its controller, or `None` when no play
/// is in progress.
///
/// A card is mid-play once it has commenced being played (Rules Reference
/// Appendix I step 3) and until it is placed in play or in a discard pile
/// (step 4). An asset at a make-room prompt counts too, even one entering
/// without being played (see [`AssetEntry`](crate::state::AssetEntry)).
///
/// Innermost because plays nest: a Fast event played to cancel the attack of
/// opportunity a non-fast play provoked runs while the first card is still
/// mid-play.
#[must_use]
pub fn play_in_progress(state: &GameState) -> Option<(InvestigatorId, &CardCode)> {
    state
        .continuations
        .iter()
        .rev()
        .find_map(|frame| match frame {
            Continuation::ActionResolution(ActionResolutionFrame {
                investigator,
                resume: ActionResume::PlayCard { card },
            })
            | Continuation::PlayFromHand(PlayFromHandFrame { investigator, card }) => {
                card.as_ref().map(|code| (*investigator, code))
            }
            Continuation::SlotDiscard(SlotDiscardFrame {
                investigator, card, ..
            }) => card.as_ref().map(|asset| (*investigator, &asset.code)),
            _ => None,
        })
}

/// Find a piece of the board by what it is: a seated card by its code, an
/// enemy or location by its id. Each panics with what *is* there. Import it as
/// `BoardLookup as _`.
pub trait BoardLookup {
    /// The one card with `code` in `investigator`'s play area or threat area
    /// (the threat area is a play area too) — to read its exhaustion, tokens
    /// or uses.
    ///
    /// # Panics
    ///
    /// Panics unless exactly one card matches, listing what is there. Seat two
    /// copies with [`Seat::in_play_as`](super::Seat::in_play_as) and address
    /// them by id.
    fn card_in_play(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> &CardInPlay;

    /// The instance id of that same card.
    ///
    /// # Panics
    ///
    /// As [`card_in_play`](Self::card_in_play).
    fn in_play(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> CardInstanceId {
        self.card_in_play(investigator, code).instance_id
    }

    /// The [`CardInstance`](OptionTarget::CardInstance) anchor of that same
    /// card — what [`pick`](super::TestSession::pick) and
    /// [`offered_at`](super::TestSession::offered_at) take for a reaction,
    /// forced or zero-action ability on a seated card.
    ///
    /// # Panics
    ///
    /// As [`card_in_play`](Self::card_in_play).
    fn card(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> OptionTarget {
        OptionTarget::CardInstance(self.in_play(investigator, code))
    }

    /// The anchor on `investigator`'s own investigator card: what
    /// [`pick`](super::TestSession::pick) takes to choose that investigator,
    /// and what a selection of investigators offers for each.
    ///
    /// # Panics
    ///
    /// If `investigator` is not seated.
    fn investigator_card(&self, investigator: InvestigatorId) -> OptionTarget;

    /// The [`DeckCard`](OptionTarget::DeckCard) anchor of the one card with
    /// `code` in `investigator`'s deck, at its position now: what
    /// [`pick`](super::TestSession::pick) takes to choose a searched or
    /// looked-at card.
    ///
    /// # Panics
    ///
    /// Panics unless exactly one card in the deck matches, listing the deck.
    /// Name a duplicated card by its position, as an `OptionTarget::DeckCard`.
    fn deck_card(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> OptionTarget;

    /// The name `investigator` is shown by, as their investigator card prints
    /// it.
    ///
    /// # Panics
    ///
    /// If `investigator` is not seated.
    fn name_of(&self, investigator: InvestigatorId) -> String;

    /// The enemy `id`.
    ///
    /// # Panics
    ///
    /// If no enemy `id` is on the board, listing the ids that are.
    fn enemy(&self, id: EnemyId) -> &Enemy;

    /// The one enemy in play, whose id a spawn minted.
    ///
    /// # Panics
    ///
    /// Panics unless exactly one enemy is in play, listing the ids there.
    fn sole_enemy(&self) -> &Enemy;

    /// The location `id`.
    ///
    /// # Panics
    ///
    /// If no location `id` is on the board, listing the ids that are.
    fn location(&self, id: LocationId) -> &Location;
}

impl BoardLookup for GameState {
    fn card_in_play(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> &CardInPlay {
        let code = code.into();
        let inv = self
            .investigators
            .get(&investigator)
            .unwrap_or_else(|| panic!("card_in_play: no investigator {investigator:?}"));
        let cards = || inv.cards_in_play.iter().chain(&inv.threat_area);
        let matches: Vec<&CardInPlay> = cards().filter(|card| card.code == code).collect();
        if let [card] = matches[..] {
            return card;
        }
        let there: Vec<String> = cards()
            .map(|card| format!("{} {:?}", card.code, card.instance_id))
            .collect();
        panic!(
            "card_in_play: {investigator:?} has {} cards {code} in play or in their threat area, \
             not exactly one; there: [{}]",
            matches.len(),
            there.join(", "),
        );
    }

    fn investigator_card(&self, investigator: InvestigatorId) -> OptionTarget {
        self.investigators
            .get(&investigator)
            .unwrap_or_else(|| panic!("investigator_card: no investigator {investigator:?}"))
            .card_anchor()
    }

    fn deck_card(&self, investigator: InvestigatorId, code: impl Into<CardCode>) -> OptionTarget {
        let code = code.into();
        let deck = &self
            .investigators
            .get(&investigator)
            .unwrap_or_else(|| panic!("deck_card: no investigator {investigator:?}"))
            .deck;
        let matches: Vec<usize> = deck
            .iter()
            .enumerate()
            .filter(|(_, card)| **card == code)
            .map(|(i, _)| i)
            .collect();
        let [index] = matches[..] else {
            panic!(
                "deck_card: {investigator:?}'s deck holds {} cards {code}, not exactly one; \
                 the deck, top first: {deck:?}",
                matches.len(),
            );
        };
        OptionTarget::DeckCard {
            investigator,
            index: DeckIndex::new(index),
        }
    }

    fn name_of(&self, investigator: InvestigatorId) -> String {
        self.investigators
            .get(&investigator)
            .unwrap_or_else(|| panic!("name_of: no investigator {investigator:?}"))
            .name
            .clone()
    }

    fn enemy(&self, id: EnemyId) -> &Enemy {
        self.enemies.get(&id).unwrap_or_else(|| {
            panic!(
                "enemy: no {id:?} on the board; there: {:?}",
                self.enemies.keys().collect::<Vec<_>>()
            )
        })
    }

    #[track_caller]
    fn sole_enemy(&self) -> &Enemy {
        let mut enemies = self.enemies.values();
        match (enemies.next(), enemies.next()) {
            (Some(enemy), None) => enemy,
            _ => panic!(
                "sole_enemy: not exactly one enemy in play; there: {:?}",
                self.enemies.keys().collect::<Vec<_>>()
            ),
        }
    }

    fn location(&self, id: LocationId) -> &Location {
        self.locations.get(&id).unwrap_or_else(|| {
            panic!(
                "location: no {id:?} on the board; there: {:?}",
                self.locations.keys().collect::<Vec<_>>()
            )
        })
    }
}
