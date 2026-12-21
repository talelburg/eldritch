//! What a finished scenario stores (ADR 0027): its **scenario result**, the
//! campaign record its game left, and that record merged back into the
//! campaign's, written in the transaction of the answer that finished it.
//!
//! The record and the result are stored in the engine's serde forms, under the
//! campaign record's format version ([`RECORD_FORMAT_VERSION`]). The engine
//! keys the result by investigator id, a seat that means nothing outside its
//! game, so the stored result keys it by investigator card code, as the
//! record is keyed.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use game_core::scenario::ScenarioEnding;
use game_core::state::{CampaignRecord, EarnedExperience, GameState, InvestigatorId};
use protocol::{CampaignId, GameId};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use crate::campaign::{self, RECORD_FORMAT_VERSION};
use crate::db;
use crate::session::SessionError;

/// A scenario result as it is stored: the engine's
/// [`ScenarioResult`](game_core::state::ScenarioResult), each investigator
/// named by their investigator card's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredResult {
    /// What each investigator's experience was counted from, and its total.
    /// An investigator with no line has no entry.
    pub(crate) experience: BTreeMap<CardCode, EarnedExperience>,
    /// The cards the resolution offered, in the order it offered them.
    pub(crate) offers: Vec<StoredOffer>,
}

/// An [`Offer`](game_core::state::Offer) as it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredOffer {
    /// The card offered.
    pub(crate) card: CardCode,
    /// The investigator who may add it, or `None` when the group chooses.
    pub(crate) investigator: Option<CardCode>,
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
    pub(crate) fn of(state: &GameState) -> Self {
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

/// The campaign record `stored` once a game created with only some of its
/// investigators has finished, leaving `played`: `played`'s investigators,
/// log, bag and difficulty, and every investigator it doesn't hold as `stored`
/// holds them.
#[must_use]
pub(crate) fn merge_back(stored: &CampaignRecord, played: CampaignRecord) -> CampaignRecord {
    let mut merged = played;
    for (code, entry) in stored.investigators() {
        if !merged.investigators().contains_key(code) {
            merged = merged.with_investigator(code.clone(), entry.clone());
        }
    }
    merged
}

/// Store what the game `game_id` of the campaign `campaign_id` leaves on
/// finishing at `state` with `ending`, on `db`, the transaction storing the
/// answer that finished it: its result row, the campaign's record merged with
/// the one the game left, and no current game for the campaign (ADR 0026).
///
/// # Errors
///
/// [`SessionError::Db`] if a read or a write fails, or the campaign's stored
/// record doesn't read; [`SessionError::Serde`] if a column fails to
/// serialize.
pub(crate) async fn store(
    db: &mut SqliteConnection,
    game_id: &GameId,
    campaign_id: &CampaignId,
    ending: ScenarioEnding,
    state: &GameState,
) -> Result<(), SessionError> {
    let scenario = state.scenario_id.as_ref().ok_or_else(|| {
        sqlx::Error::Decode("a game started from its inputs has a scenario".into())
    })?;
    let played = state.campaign_record().clone();
    sqlx::query(
        "INSERT INTO scenario_results \
         (game_id, campaign_id, scenario, ending, record, result, format_version, finished_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(game_id.as_str())
    .bind(campaign_id.as_str())
    .bind(scenario.as_str())
    .bind(serde_json::to_string(&ending)?)
    .bind(serde_json::to_string(&played)?)
    .bind(serde_json::to_string(&StoredResult::of(state))?)
    .bind(RECORD_FORMAT_VERSION)
    .bind(db::unix_millis())
    .execute(&mut *db)
    .await?;
    let stored = campaign::record_in(&mut *db, campaign_id).await?;
    campaign::finish(db, campaign_id, &merge_back(&stored, played)).await
}
