//! The answers to a finished scenario's **offers**, which the campaign page
//! asks (GLOSSARY **Offer**).
//!
//! The Gathering offers Lita Chantler 01117. After no resolution or
//! Resolution 1 it names the lead (*"The lead investigator earns the Lita
//! Chantler card and may include it in his or her deck."*), whose holder
//! answers yes or no. After Resolution 3 it names nobody (*"If the lead
//! investigator was killed, choose an investigator to earn the Lita Chantler
//! card."*), and the creator answers with a living investigator of the
//! campaign, or nobody. Resolution 3 kills everyone who hasn't resigned, and
//! nobody has: it is reached only *"If the investigators are at Act 1 or 2"*
//! (01107's reverse), the scenario's one Resign is on the Parlor 01115, and
//! until act 3 *"You cannot move into the Parlor."* (01115's reverse). So the
//! living are those who didn't play that game, used by an abandoned one or not.
//!
//! The campaign stores the answers keyed to the game whose result offered
//! them ([`OfferAnswers`]), and Start applies them to the record and marks
//! them applied rather than clearing them, so a game abandoned after that
//! Start doesn't ask them again.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use game_core::state::CampaignRecord;
use serde::{Deserialize, Serialize};

use crate::GameId;

/// An answer to an offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferAnswer {
    /// The card joins this investigator's earned cards at Start: the one the
    /// offer names, or the one the creator chose for an offer naming nobody.
    Accepted {
        /// The investigator who earns the card.
        investigator: CardCode,
    },
    /// Nobody takes the card, for the rest of the campaign: the Official
    /// FAQ's *"There is no rule which allows you to remove cards from your
    /// deck at will."* holds both ways.
    Declined,
}

/// One offer of the last finished scenario that the campaign page asks, with
/// its answer so far.
///
/// An offer naming an investigator killed or driven insane isn't asked, and
/// counts as declined. The Gathering can't make one: it offers before the
/// trauma Resolution 1 deals, and no ending of it kills the lead it names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedOffer {
    /// Its position among the result's offers: what an answer names.
    pub offer: usize,
    /// The card offered.
    pub card: CardCode,
    /// The investigator offered it, whose holder answers, or `None` when the
    /// creator chooses who earns it.
    pub investigator: Option<CardCode>,
    /// Its answer, or `None` while it is unanswered: Start waits for it.
    pub answer: Option<OfferAnswer>,
}

impl AskedOffer {
    /// Whether the answer accepts the card for `investigator`.
    #[must_use]
    pub fn accepted_for(&self, investigator: &CardCode) -> bool {
        matches!(
            &self.answer,
            Some(OfferAnswer::Accepted { investigator: accepted }) if accepted == investigator
        )
    }
}

/// The answers a campaign stores to the offers of its last finished
/// scenario, keyed to that scenario's game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswers {
    /// The game whose result made the offers.
    pub game: GameId,
    /// Each answered offer's answer, by its position among the result's
    /// offers.
    pub answers: BTreeMap<usize, OfferAnswer>,
    /// Whether a Start has applied them to the campaign record. Applied
    /// answers are never asked or applied again.
    pub applied: bool,
}

/// `record` with every accepted answer of `offers` applied.
///
/// The card is written into the earned cards of the investigator who accepted
/// it, which every later Start seats
/// ([`Decklist::seated`](cards::decklist::Decklist::seated)).
#[must_use]
pub fn apply(offers: &[AskedOffer], record: &CampaignRecord) -> CampaignRecord {
    offers.iter().fold(record.clone(), |record, offer| {
        let Some(OfferAnswer::Accepted { investigator }) = &offer.answer else {
            return record;
        };
        let mut entry = record.investigator_entry(investigator);
        entry.earned_cards.push(offer.card.clone());
        record.with_investigator(investigator.clone(), entry)
    })
}
