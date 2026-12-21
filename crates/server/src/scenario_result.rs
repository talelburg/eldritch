//! What a finished scenario stores (ADR 0027): its **scenario result**, the
//! campaign record its game left, and that record merged back into the
//! campaign's, written in the transaction of the answer that finished it.
//!
//! The record and the result are stored in the engine's serde forms, under the
//! campaign record's format version ([`RECORD_FORMAT_VERSION`]). The engine
//! keys the result by investigator id, a seat that means nothing outside its
//! game, so the stored result keys it by investigator card code, as the
//! record is keyed.
//!
//! The results are read back as the **scenarios played**, in the order they
//! finished, which the campaign's sequence names the next scenario from
//! ([`campaign::next_scenario`]). A result row this build can't read makes its
//! campaign unresumable, as an unreadable record does.

use std::collections::BTreeMap;

use card_dsl::card_data::CardCode;
use game_core::scenario::{ScenarioEnding, ScenarioId};
use game_core::state::{CampaignRecord, EarnedExperience, GameState, InvestigatorId};
use protocol::{CampaignId, GameId};
use scenarios::campaign::PlayedScenario;
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};

use crate::campaign::{self, RECORD_FORMAT_VERSION};
use crate::db;
use crate::session::{SessionError, UnresumableReason};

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
///
/// # Panics
///
/// If `state` names no scenario: a game started from its inputs always does.
pub(crate) async fn store(
    db: &mut SqliteConnection,
    game_id: &GameId,
    campaign_id: &CampaignId,
    ending: ScenarioEnding,
    state: &GameState,
) -> Result<(), SessionError> {
    let scenario = state
        .scenario_id
        .as_ref()
        .expect("store: a game started from its inputs has a scenario");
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
    campaign::finish(db, campaign_id, &played.merge_back(&stored)).await
}

/// A campaign's `scenario_results` rows, in the order they finished, as
/// [`stored_results`] reads them: not yet read.
pub(crate) struct StoredResults(Vec<ResultColumns>);

/// A `scenario_results` row's columns as [`stored_results`] selects them.
#[derive(sqlx::FromRow)]
struct ResultColumns {
    /// The scenario finished.
    scenario: String,
    /// Its ending's JSON.
    ending: String,
    /// The JSON of the campaign record its game left.
    record: String,
    /// The JSON of its [`StoredResult`].
    result: String,
    /// The [`RECORD_FORMAT_VERSION`] it was written in.
    format_version: i64,
}

impl StoredResults {
    /// The scenarios the campaign has played, in the order they finished.
    ///
    /// # Errors
    ///
    /// [`UnresumableReason::ResultVersion`] if a row was written in a format
    /// this build doesn't read, and [`UnresumableReason::Result`] if its
    /// ending, record or result doesn't parse: the campaign is unresumable,
    /// and stays listed and deletable.
    pub(crate) fn read(&self) -> Result<Vec<PlayedScenario>, UnresumableReason> {
        self.0
            .iter()
            .map(|row| {
                if row.format_version != RECORD_FORMAT_VERSION {
                    return Err(UnresumableReason::ResultVersion {
                        found: row.format_version,
                    });
                }
                let scenario = ScenarioId::new(row.scenario.clone());
                let unparsed = |column: &str, error: serde_json::Error| UnresumableReason::Result {
                    scenario: scenario.clone(),
                    reason: format!("{column}: {error}"),
                };
                let ending: ScenarioEnding =
                    serde_json::from_str(&row.ending).map_err(|error| unparsed("ending", error))?;
                serde_json::from_str::<CampaignRecord>(&row.record)
                    .map_err(|error| unparsed("record", error))?;
                serde_json::from_str::<StoredResult>(&row.result)
                    .map_err(|error| unparsed("result", error))?;
                Ok(PlayedScenario { scenario, ending })
            })
            .collect()
    }
}

/// The campaign `campaign_id`'s stored results, in the order they finished.
///
/// # Errors
///
/// The database failed.
pub(crate) async fn stored_results(
    db: &SqlitePool,
    campaign_id: &CampaignId,
) -> Result<StoredResults, sqlx::Error> {
    let rows = sqlx::query_as(
        "SELECT scenario, ending, record, result, format_version FROM scenario_results \
         WHERE campaign_id = ? ORDER BY result_id",
    )
    .bind(campaign_id.as_str())
    .fetch_all(db)
    .await?;
    Ok(StoredResults(rows))
}
