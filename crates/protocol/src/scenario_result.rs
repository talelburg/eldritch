//! What a finished scenario leaves, as a campaign keeps it (ADR 0027), and
//! **What happened** in it: the summary the campaign page shows of the last
//! scenario played.
//!
//! A [`FinishedScenario`] is one stored scenario result with the campaign
//! records around it: the record as it stood at Start, and the record the
//! game left. [`FinishedScenario::what_happened`] compares the two, so what
//! changed the record between scenarios (an offer accepted at Start, an
//! upgrade) is never credited to the scenario. It does no I/O: the server
//! reads the stored row, and the page, the resolution overlay and the
//! History read the summary.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{
    CampaignNote, CampaignRecord, EarnedExperience, GameState, InvestigatorFate, InvestigatorId,
};
use serde::{Deserialize, Serialize};

use crate::GameId;

/// A scenario result as it is stored: the engine's
/// [`ScenarioResult`](game_core::state::ScenarioResult), each investigator
/// named by their investigator card's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredResult {
    /// What each investigator's experience was counted from, and its total.
    /// An investigator with no line has no entry.
    pub experience: BTreeMap<CardCode, EarnedExperience>,
    /// The cards the resolution offered, in the order it offered them.
    pub offers: Vec<StoredOffer>,
}

/// An [`Offer`](game_core::state::Offer) as it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredOffer {
    /// The card offered.
    pub card: CardCode,
    /// The investigator who may add it, or `None` when the group chooses.
    pub investigator: Option<CardCode>,
}

impl StoredResult {
    /// The scenario result `state` holds, each investigator named by their
    /// card code.
    ///
    /// # Panics
    ///
    /// If the result names an investigator nobody is seated as: the engine
    /// writes it only of seated investigators, and never unseats one.
    #[must_use]
    pub fn of(state: &GameState) -> Self {
        let code = |id: InvestigatorId| -> CardCode {
            state
                .investigators
                .get(&id)
                .unwrap_or_else(|| panic!("StoredResult::of: {id:?} is in the result, not seated"))
                .investigator_card
                .code
                .clone()
        };
        let result = state.scenario_result();
        Self {
            experience: result
                .experience()
                .iter()
                .map(|(id, earned)| (code(*id), earned.clone()))
                .collect(),
            offers: result
                .offers()
                .iter()
                .map(|offer| StoredOffer {
                    card: offer.card.clone(),
                    investigator: offer.investigator.map(code),
                })
                .collect(),
        }
    }
}

/// A scenario the campaign has finished, as it is stored: which it was, how it
/// ended, the campaign record as it stood at its Start and as its game left
/// it, and its [`StoredResult`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedScenario {
    /// The game it was played in: what the answers to its offers are keyed
    /// to ([`OfferAnswers`](crate::offer::OfferAnswers)).
    pub game: GameId,
    /// The scenario finished.
    pub scenario: ScenarioId,
    /// How it ended.
    pub ending: ScenarioEnding,
    /// The record its game was created with: only the investigators who
    /// played it. `None` for a result stored before the record at Start was
    /// kept, whose game no longer said: it is compared with an empty record.
    pub record_at_start: Option<CampaignRecord>,
    /// The record its game left: only the investigators who played it.
    pub record: CampaignRecord,
    /// Its experience lines and offers.
    pub result: StoredResult,
}

impl FinishedScenario {
    /// What happened in the scenario: the notes it recorded, and for each
    /// investigator who played it, the trauma they took, the experience they
    /// earned with its lines, and whether they were killed or driven insane.
    #[must_use]
    pub fn what_happened(&self) -> WhatHappened {
        let recorded_before = |note: &CampaignNote| {
            self.record_at_start
                .as_ref()
                .is_some_and(|before| before.log().is_recorded(note))
        };
        // TODO(#1669): a note the scenario recorded and then crossed out is
        // left out of What happened. History should decide whether to show it.
        let notes = self
            .record
            .log()
            .notes()
            .iter()
            .filter(|logged| !logged.crossed_out && !recorded_before(&logged.note))
            .map(|logged| logged.note.clone())
            .collect();
        let investigators = self
            .record
            .investigators()
            .iter()
            .map(|(code, after)| {
                let before = self
                    .record_at_start
                    .as_ref()
                    .map(|before| before.investigator_entry(code))
                    .unwrap_or_default();
                WhatHappenedTo {
                    investigator: code.clone(),
                    physical_trauma: after.physical_trauma.saturating_sub(before.physical_trauma),
                    mental_trauma: after.mental_trauma.saturating_sub(before.mental_trauma),
                    experience: self.result.experience.get(code).cloned(),
                    fate: if after.fate == before.fate {
                        InvestigatorFate::Alive
                    } else {
                        after.fate
                    },
                }
            })
            .collect();
        WhatHappened {
            scenario: self.scenario.clone(),
            ending: self.ending,
            notes,
            investigators,
        }
    }
}

/// **What happened** in a finished scenario, as the campaign page shows it:
/// built by [`FinishedScenario::what_happened`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatHappened {
    /// The scenario.
    pub scenario: ScenarioId,
    /// How it ended.
    pub ending: ScenarioEnding,
    /// The notes it recorded in the campaign log, in the order recorded.
    pub notes: Vec<CampaignNote>,
    /// Each investigator who played it, by card code.
    pub investigators: Vec<WhatHappenedTo>,
}

/// What a finished scenario did to one investigator who played it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatHappenedTo {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// The physical trauma they took.
    pub physical_trauma: u8,
    /// The mental trauma they took.
    pub mental_trauma: u8,
    /// The experience they earned, with what it was counted from, or `None`
    /// when nothing was counted for them.
    pub experience: Option<EarnedExperience>,
    /// [`Killed`](InvestigatorFate::Killed) or
    /// [`Insane`](InvestigatorFate::Insane) when the scenario did it, and
    /// [`Alive`](InvestigatorFate::Alive) otherwise.
    pub fate: InvestigatorFate,
}

#[cfg(test)]
mod tests;
