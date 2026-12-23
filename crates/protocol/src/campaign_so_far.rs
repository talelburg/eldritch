//! What a campaign has come to by now, as the campaign log drawer tells it.
//!
//! [`CampaignSoFar`] is one value, which the campaign page's view and a game's
//! `Hello` both carry. During a game it stands as Start left it: the game's own
//! campaign record is the current one for its log and for those it seats, and
//! nothing here changes until the game finishes.

use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioId;
use game_core::state::InvestigatorRecord;
use serde::{Deserialize, Serialize};

use crate::scenario_result::WhatHappened;

/// Which campaign is played, what happened in each scenario it has finished,
/// and what it has recorded of each of its investigators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignSoFar {
    /// Which campaign is played: its `scenarios` id, by which the client finds
    /// its introduction.
    pub campaign: String,
    /// What happened in each finished scenario, in the order they finished.
    pub finished: Vec<WhatHappened>,
    /// The campaign's investigators, in seating order, whether they play, sit
    /// out or never play again.
    pub investigators: Vec<InvestigatorSoFar>,
}

/// One investigator of a [`CampaignSoFar`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigatorSoFar {
    /// The investigator's card code.
    pub investigator: CardCode,
    /// Their entry in the campaign record.
    pub record: InvestigatorRecord,
    /// The scenario the first Start that seated them played, or `None` until
    /// one has.
    pub first_seated_for: Option<ScenarioId>,
}

impl CampaignSoFar {
    /// What happened in the scenario finished last, or `None` before the
    /// first finish.
    #[must_use]
    pub fn last_finished(&self) -> Option<&WhatHappened> {
        self.finished.last()
    }

    /// The campaign record's entry of the investigator `code`, or `None` if
    /// the campaign has no such investigator.
    #[must_use]
    pub fn record_of(&self, code: &CardCode) -> Option<&InvestigatorRecord> {
        self.investigators
            .iter()
            .find(|one| one.investigator == *code)
            .map(|one| &one.record)
    }
}

/// What a game's `Hello` says of the campaign it is played in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelloCampaign {
    /// The campaign as Start left it.
    SoFar(CampaignSoFar),
    /// The game can be played, but this build can't read what its campaign
    /// stores beside it, such as an earlier scenario's result.
    Unreadable {
        /// Which campaign is played: its `scenarios` id.
        campaign: String,
    },
}

impl HelloCampaign {
    /// Which campaign is played: its `scenarios` id.
    #[must_use]
    pub fn campaign(&self) -> &str {
        match self {
            Self::SoFar(so_far) => &so_far.campaign,
            Self::Unreadable { campaign } => campaign,
        }
    }

    /// The campaign as Start left it, or `None` when it can't be read.
    #[must_use]
    pub fn so_far(&self) -> Option<&CampaignSoFar> {
        match self {
            Self::SoFar(so_far) => Some(so_far),
            Self::Unreadable { .. } => None,
        }
    }
}
